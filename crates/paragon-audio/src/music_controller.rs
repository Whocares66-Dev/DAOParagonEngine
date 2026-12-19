//! The music controller (`MusicController`, the sound manager's +0x120): which theme plays (the area's), which track of
//! it (the game mode's, or one a sound asked for), and the `music_state` with its delay. The theme it drives makes the
//! change sound right ([`crate::music_theme::Theme`]).
//!
//! What happens, in order:
//! - an area's load end names the theme ([`MusicController::set_theme`]): the same name changes nothing, an empty one
//!   stops the music, another changes theme and has the next update ask for the mode's track again; leaving an area
//!   sets the `music_state` to 0 at once ([`MusicController::set_intensity`]);
//! - a sound's `#music:` order asks for a track at once or after its delay ([`MusicController::play_track`]);
//! - once a frame ([`MusicController::update`], 0x005BB630): the pending `music_state` counts down (not while loading)
//!   and is applied; in an unchanged mode the pending track counts down and is asked for; on a mode change the pending
//!   track is cancelled and the mode's track asked for; then the theme's own update.
//!
//! Left out: the one-shot theme (+0x92 and +0x38, `Update`'s return at 0x005BB9B3), which no caller sets (every
//! `SetTheme` passes false: 0x005BB9C8, 0x005BBA5D, 0x005BBB00's, 0x0064CC88, 0x0067C1F8); and `RestartTheme` as a
//! load ends (0x005BB6D1), which reloads only a theme whose project file changed ([`crate::music_theme`]'s head). The
//! volume a theme taken is given again (`SetVolume` 0x005B7130: the controller's own 1.0 times the options' music
//! volume) is the host mixer's, which lays the options' volume on every music voice.

use crate::event::MusicOrder;
use crate::music_theme::{COMBAT, DEATH, MAIN, MusicHost, THEME_CHANGE_FRAMES, Theme};
use crate::music_volume_trigger::MusicStateOrder;
use paragon_types::GameMode;

/// The character creation's track.
const CHARGEN: &str = "chargen";
/// The seconds of combat after the interface, a conversation or a cutscene before the combat track is asked for (the
/// float 6.0 at 0x00AFED38).
pub const COMBAT_AFTER_SCENE_S: f32 = 6.0;

/// A track asked for after a delay (+0x5C, its hand-back +0x78, its delay +0x7C).
#[derive(Clone, Debug, PartialEq)]
struct PendingTrack {
    name: String,
    return_to_main: bool,
    delay_s: f32,
}

/// The music controller.
#[derive(Clone, Debug, Default)]
pub struct MusicController {
    /// The theme's name as it was given (+0x1C, `music\Mage Origin`); none before the first.
    theme_name: Option<String>,
    /// The theme (the wrapper at +0x58, made by the first theme asked for).
    theme: Option<Theme>,
    /// The game mode last acted on (+0x54); `Invalid` (-1) after a theme change, so the next update asks again.
    last_mode: GameMode,
    pending_track: Option<PendingTrack>,
    /// The `music_state` waiting for its delay (+0x8C, +0x88).
    pending_state: Option<MusicStateOrder>,
    /// `AudioOptions.MusicSystemDisabled` (+0x91, set by `MusicController::Initialize` 0x005B6CB0).
    disabled: bool,
}

impl MusicController {
    /// `MusicController::Initialize` (0x005B6CB0): records whether `AudioOptions.MusicSystemDisabled`
    /// disables the music controller (`SetTheme` 0x005BB510 stops any active theme and refuses new ones).
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
    }

    /// Whether the music system is disabled by `AudioOptions.MusicSystemDisabled`.
    #[cfg(test)]
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }
    /// The theme's name as it was given; none before the first.
    #[cfg(test)]
    pub fn theme_name(&self) -> Option<&str> {
        self.theme_name.as_deref()
    }

    /// The theme, once one has been asked for.
    pub fn theme(&self) -> Option<&Theme> {
        self.theme.as_ref()
    }

    /// The track the music's ducking events follow (`UpdateDucks` 0x005BCCD0: `IsThemePlaying` 0x005B70A0, the theme
    /// playing with its channels active, and its current track's name).
    pub fn sounding_track(&self, host: &impl MusicHost) -> Option<&str> {
        let theme = self.theme.as_ref()?;
        theme.is_playing(host, true).then(|| theme.current_track())
    }

    /// `SetTheme` (0x005BB510): an empty name stops the theme (`StopTheme` 0x005B7080; nothing kept changes); the name
    /// kept changes nothing (a theme asked for the first time is never the one kept); else the theme changes over
    /// [`THEME_CHANGE_FRAMES`] frames, the name is kept where the theme takes it, and the next update asks for the
    /// mode's track again either way.
    pub fn set_theme(&mut self, name: &str, host: &mut impl MusicHost) {
        if self.disabled || name.is_empty() {
            if let Some(theme) = &mut self.theme {
                theme.stop(host);
            }
            return;
        }
        if self.theme.is_some() && self.theme_name.as_deref() == Some(name) {
            return;
        }
        let theme = self.theme.get_or_insert_with(Theme::default);
        if theme.set_theme(name, THEME_CHANGE_FRAMES, host) {
            self.theme_name = Some(name.to_owned());
        }
        self.last_mode = GameMode::Invalid;
    }

    /// `PlayTrack` (0x005B70C0), a sound's `#music:` order as it starts: refused with no theme; a delay of 0 or less
    /// asks the theme at once (`SetTrack` 0x005B7110, which forwards to the theme with a theme and does nothing
    /// without); a longer one waits in the controller, a mode change cancelling it.
    pub fn play_track(&mut self, order: &MusicOrder) {
        let Some(theme) = &mut self.theme else { return };
        if order.delay <= 0.0 {
            theme.set_track(&order.track, order.return_to_main, false);
        } else {
            self.pending_track = Some(PendingTrack {
                name: order.track.clone(),
                return_to_main: order.return_to_main,
                delay_s: order.delay,
            });
        }
    }

    /// `ReturnToMainIfFlagged` (0x005B73F0), as a cut's skip finds no marker left: a track that hands back to `main`
    /// does so now, forced (clearing its hand-back).
    pub fn return_to_main_if_flagged(&mut self) {
        if let Some(theme) = &mut self.theme
            && theme.returns_to_main()
        {
            theme.set_track(MAIN, false, true);
        }
    }

    /// `SetIntensity` (0x005B6CD0): the `music_state` and its delay, replacing any waiting, with a theme or without.
    pub fn set_intensity(&mut self, order: MusicStateOrder) {
        self.pending_state = Some(order);
    }

    /// `MusicController::Update` (0x005BB630), once a frame with the sound manager's mode. The host supplies
    /// the frame clock and follows the resulting theme events on its mixer.
    pub fn update(&mut self, mode: GameMode, dt: f32, host: &mut impl MusicHost) {
        let Some(theme) = &mut self.theme else { return };
        if mode != GameMode::Loading
            && let Some(order) = &mut self.pending_state
            && order.delay_s >= 0.0
        {
            order.delay_s -= dt;
            if order.delay_s <= 0.0 {
                theme.set_music_state(order.state as f32, host);
                self.pending_state = None;
            }
        }
        if mode == self.last_mode {
            if let Some(pending) = &mut self.pending_track
                && pending.delay_s >= 0.0
            {
                pending.delay_s -= dt;
                if pending.delay_s <= 0.0
                    && let Some(pending) = self.pending_track.take()
                    && !pending.name.is_empty()
                {
                    theme.set_track(&pending.name, pending.return_to_main, false);
                }
            }
        } else {
            self.pending_track = None;
            let from_scene = matches!(self.last_mode, GameMode::Gui | GameMode::Dialog | GameMode::Cutscene);
            match mode_track(mode, self.last_mode) {
                Some(COMBAT) if from_scene => {
                    self.pending_track = Some(PendingTrack {
                        name: COMBAT.to_owned(),
                        return_to_main: false,
                        delay_s: COMBAT_AFTER_SCENE_S,
                    });
                }
                Some(track) => theme.set_track(track, false, false),
                None => {}
            }
            self.last_mode = mode;
        }
        theme.update(dt, matches!(mode, GameMode::Dialog | GameMode::Cutscene), host);
    }
}

/// The track a mode asks for as it is entered (0x005BB6D1..0x005BB957): combat `combat`; explore and the start menu
/// `main`; a conversation and a cutscene `main` unless one comes from the other; death `death`; character creation
/// `chargen`; any other mode none.
fn mode_track(mode: GameMode, from: GameMode) -> Option<&'static str> {
    match mode {
        GameMode::Combat => Some(COMBAT),
        GameMode::Explore | GameMode::Pregame => Some(MAIN),
        GameMode::Dialog if from != GameMode::Cutscene => Some(MAIN),
        GameMode::Cutscene if from != GameMode::Dialog => Some(MAIN),
        GameMode::Dead => Some(DEATH),
        GameMode::CharGen => Some(CHARGEN),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music_theme::ThemeState;
    use crate::tests_support::FakeMusicHost;

    /// The theme `music/town` loaded, `main` playing in explore.
    fn playing_main(host: &mut FakeMusicHost) -> MusicController {
        let mut music = MusicController::default();
        music.set_theme("music/town", host);
        for _ in 0..40 {
            host.tick(100);
            music.update(GameMode::Explore, 0.1, host);
        }
        assert_eq!(
            music.theme().map(|t| (t.state(), t.current_track())),
            Some((ThemeState::Playing, MAIN))
        );
        music
    }

    // 0x005BB5BB then 0x005BB5EE: a name the theme refuses (no `/`) keeps the name kept, and the mode's track is asked
    // again at the next update (+0x54 = -1); the first name asked for is never "the same" (0x005BB560).
    #[test]
    fn a_refused_theme_keeps_the_name_and_asks_the_modes_track_again() {
        let mut host = FakeMusicHost::town();
        let mut music = playing_main(&mut host);
        // The next Explore update should replace this request with main (0x005BB630).
        music.play_track(&MusicOrder {
            track: COMBAT.to_owned(),
            return_to_main: false,
            delay: 0.0,
        });
        music.set_theme("camp", &mut host);
        assert_eq!(music.theme_name(), Some("music/town"));
        music.update(GameMode::Explore, 0.1, &mut host);
        assert_eq!(music.sounding_track(&host), Some("main"));
        let mut first = MusicController::default();
        first.set_theme("camp", &mut host);
        assert_eq!(first.theme_name(), None);
        // PlayTrack (0x005B70C0) can now queue a request even though the first name was refused.
        first.play_track(&MusicOrder {
            track: COMBAT.to_owned(),
            return_to_main: false,
            delay: 0.0,
        });
        assert_eq!(first.theme().map(Theme::pending_track), Some("combat"));
    }

    // PlayTrack 0x005B70D1..0x005B70D9: a NaN delay is unordered against 0, so it is stored; the update's countdown
    // (0x005BB6A0) takes only a delay at or above 0, so it never fires.
    #[test]
    fn a_track_with_a_nan_delay_waits_for_ever() {
        let mut host = FakeMusicHost::town();
        let mut music = playing_main(&mut host);
        music.play_track(&MusicOrder {
            track: COMBAT.to_owned(),
            return_to_main: false,
            delay: f32::NAN,
        });
        for _ in 0..100 {
            music.update(GameMode::Explore, 0.1, &mut host);
        }
        assert_eq!(music.theme().map(Theme::current_track), Some(MAIN));
    }

    // ReturnToMainIfFlagged 0x005B73F0 (from a cut's skip with no marker left): only the playing track's hand-back
    // (+0x15C, `GetReturnToMainOnEnd` 0x005C3A50) asks for `main`, forced (clearing it); none, nothing; no theme,
    // nothing.
    #[test]
    fn a_cuts_skip_returns_to_main_only_from_a_hand_back_track() {
        let mut host = FakeMusicHost::town();
        let mut music = playing_main(&mut host);
        music.return_to_main_if_flagged();
        assert_eq!(
            music.theme().map(Theme::pending_track),
            Some(""),
            "main hands nothing back"
        );
        music.play_track(&MusicOrder {
            track: "bhm_mage_end".to_owned(),
            return_to_main: true,
            delay: 0.0,
        });
        for _ in 0..40 {
            host.tick(100);
            music.update(GameMode::Explore, 0.1, &mut host);
        }
        assert_eq!(music.theme().map(Theme::returns_to_main), Some(true));
        music.return_to_main_if_flagged();
        let theme = music.theme().expect("a theme");
        assert_eq!((theme.pending_track(), theme.returns_to_main()), (MAIN, false));
        let mut none = MusicController::default();
        none.return_to_main_if_flagged();
        assert!(none.theme().is_none());
    }

    // MusicController::Initialize (0x005B6CB0) and SetTheme (0x005BB510): when musicDisabled is set,
    // SetTheme stops any active theme and refuses to load or start a new one.
    #[test]
    fn disabled_music_controller_refuses_new_themes_and_stops_active_theme() {
        let mut host = FakeMusicHost::town();
        let mut disabled = MusicController::default();
        disabled.set_disabled(true);
        assert!(disabled.is_disabled());
        disabled.set_theme("music/town", &mut host);
        disabled.update(GameMode::Explore, 0.1, &mut host);
        assert!(disabled.theme().is_none());
        assert_eq!(disabled.theme_name(), None);
        assert!(!host.plays(MAIN));

        let mut active = playing_main(&mut host);
        active.set_disabled(true);
        active.set_theme("music/_menu", &mut host);
        assert_eq!(active.theme().map(Theme::state), Some(ThemeState::Stopped));
        assert!(!host.plays(MAIN));
    }
}
