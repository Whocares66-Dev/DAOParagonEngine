//! Music host interface, theme constants, state enum, and sync-point helpers.

/// A music event the host made for the theme (an FMOD `Event*` of the theme's group): a track or a stinger.
pub type MusicEvent = u64;

/// What FMOD answers of an event (`Event::getState`): `FMOD_EVENT_STATE_LOADING` (2), `PLAYING` (8) and
/// `CHANNELSACTIVE` (0x10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventState {
    pub loading: bool,
    pub playing: bool,
    pub channels_active: bool,
}

/// The player behind the theme: the FMOD calls `CMusicThemeContent_FMOD` makes, as Paragon's host answers them.
pub trait MusicHost {
    /// The theme's project and its event group are loaded (`EventSystem::load` of `<project>.fev` unless it is the one
    /// loaded, then `EventProject::getGroup`, `LoadTheme` 0x005C27A0): false when either is missing.
    fn load_group(&mut self, project: &str, group: &str) -> bool;
    /// The loaded group's `stingers` subgroup (`EventGroup::getGroup`): whether it has one.
    fn stingers(&mut self) -> bool;
    /// An event of the loaded group by its name under the group (`EventGroup::getEvent`, `main`, `stingers/to_main`),
    /// made with no reverb (its wet level -60 dB, property 0x22) and FMOD's own fade-in set to 0; the same name gives
    /// the same event. None where the group has no such event.
    fn event(&mut self, name: &str) -> Option<MusicEvent>;
    /// The event's designed fade-in, ms (property 0x24, read before it is set to 0).
    fn fade_in_ms(&self, event: MusicEvent) -> i32;
    /// `Event::start`: the event plays from its start, paused if it is paused.
    fn start(&mut self, event: MusicEvent);
    /// `Event::setPaused`.
    fn set_paused(&mut self, event: MusicEvent, paused: bool);
    /// `Event::stop`: at once, or over the event's own fade-out.
    fn stop(&mut self, event: MusicEvent, immediate: bool);
    /// `Event::getState`.
    fn state(&self, event: MusicEvent) -> EventState;
    /// The place of the event's first channel, ms (`GetChannelGroupPositionMs` 0x005BF2C0): none without a channel.
    fn position_ms(&self, event: MusicEvent) -> Option<u32>;
    /// `SetChannelGroupPositionMs` (0x005BF470): every channel of the event to this place, ms.
    fn set_position_ms(&mut self, event: MusicEvent, ms: u32);
    /// The sync points of the sound the event's channel plays, ms, in the sound's order (`CollectSyncPoints`
    /// 0x005C47D0).
    fn sync_points_ms(&self, event: MusicEvent) -> Vec<u32>;
    /// The event's `music_state` parameter (`SetMusicStateParameter`).
    fn set_music_state(&mut self, event: MusicEvent, value: f32);
    /// The theme's volume on the event: the playing track's fade (`SetVolume`, slot 6, 0x005BFFC0).
    fn set_volume(&mut self, event: MusicEvent, factor: f32);
    /// The theme's events are let go as the theme changes (state 2 drops every pointer).
    fn release_events(&mut self);
}

/// The explore track (the string at 0x00AFEBD8).
pub const MAIN: &str = "main";
/// The combat track (the string at 0x00AFED3C).
pub const COMBAT: &str = "combat";
/// The death screen's track.
pub const DEATH: &str = "death";

/// How far past the old track's place the new track starts, ms (the `ADD EAX, 0x190` at 0x005C4D2E).
pub const SYNC_LEAD_MS: u32 = 400;
/// How far on from the old track's place a sync point is still taken, ms (the `CMP EAX, 0x3a98` at 0x005C4E0D).
pub const SYNC_WINDOW_MS: u32 = 15_000;
/// The frames a theme change waits before it stops the old theme (`MusicController::SetTheme` passes 5 to slot 1).
pub const THEME_CHANGE_FRAMES: i32 = 5;
/// The seconds a switch waits on a loading track, an old track short of its place or a new track that does not move
/// (the float 12.0 at 0x00AFF8A4).
pub(super) const SWITCH_WAIT_S: f32 = 12.0;
/// The fade factor the new track starts from as it is let go (0x38D1B717 at 0x005C4FBF): just above 0, so the fade
/// runs.
pub(super) const FADE_START: f32 = 1e-4;

/// The theme's state (+0x128). A script or a save sees none of it; it decides what is heard and when.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeState {
    /// 1: nothing asked for, or a theme loaded and no track yet.
    #[default]
    Stopped,
    /// 2: a theme change waits for the old theme to fall silent, then loads the new one.
    ChangingTheme,
    /// 3: a switch waits for its stinger to load.
    StingerLoading,
    /// 4: the new track is started paused and waited for.
    TrackLoading,
    /// 5: the new track waits for the old one to reach the place it starts at.
    AwaitingStart,
    /// 6: the new track is let go and the old one waits for it to move.
    CrossingOver,
    /// 7: the stinger plays out.
    StingerEnding,
    /// 8: a track plays.
    Playing,
    /// 9: a theme change waits this many frames before it stops the old theme.
    ThemeChangeDelay { frames: i32 },
}

/// `IsMusicEventPlaying` (0x005BFE60): an event plays while FMOD says it is playing or has channels active; with
/// `need_channels`, only while both.
pub(super) fn is_event_playing(host: &impl MusicHost, event: Option<MusicEvent>, need_channels: bool) -> bool {
    event.is_some_and(|event| {
        let state = host.state(event);
        if need_channels {
            state.playing && state.channels_active
        } else {
            state.playing || state.channels_active
        }
    })
}

/// The new track's start on the old one's timeline (state 4, 0x005C4D90..0x005C4E0D): the first of the new track's sync
/// points past the old track's place plus [`SYNC_LEAD_MS`], taken where it is less than [`SYNC_WINDOW_MS`] on from the
/// old place (both compares unsigned); else none.
pub fn sync_point(old_ms: u32, points_ms: impl IntoIterator<Item = u32>) -> Option<u32> {
    let first = points_ms
        .into_iter()
        .find(|&point| old_ms.wrapping_add(SYNC_LEAD_MS) < point)?;
    (first.wrapping_sub(old_ms) < SYNC_WINDOW_MS).then_some(first)
}
