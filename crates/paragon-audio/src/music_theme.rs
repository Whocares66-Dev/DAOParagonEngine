//! The music theme: one theme's tracks and the crossing from one track to the next (`CMusicThemeContent_FMOD`, the
//! one implementation of the theme interface, made for the music controller by the renderer's slot 11).
//!
//! What it is for: the game asks for a theme (an event group of a music project, `music/Mage Origin`) and, inside it,
//! for a track by name (`main`, `combat`, `death`, a scene's own); the theme makes the change sound right. A theme
//! change stops every track, waits five frames, loads the group and plays nothing until a track is asked for. A track
//! change is made only from rest (stopped or playing): the new track is made paused, its stinger (if the crossing has
//! one) is loaded, the new track is started paused, positioned on the old one's timeline when both are `main` or
//! `combat` (the old track's place 400 ms on, moved to the new track's next sync point within 15 s), unpaused when the
//! old track reaches that place, faded in over its designed fade-in, and the old track is stopped once the new one
//! moves. A track asked for while a switch has not yet sounded abandons it.
//!
//! The order of a frame ([`Theme::update`], 0x005C4B10): the fade of the new track steps first, then the state runs:
//! 1. stopped or playing: a track that hands back to `main` and has stopped sounding asks for `main`; a track asked for
//!    is switched to (`Theme::switch_track`, 0x005C2D00);
//! 2. changing theme: once nothing sounds, the theme's group is loaded (`Theme::load_theme`, 0x005C27A0);
//! 3. the stinger loading: then the new track is started, paused;
//! 4. the new track loading: up to 12 s; a newer track asked for before it sounds abandons the switch; then the start
//!    place on the old track's timeline;
//! 5. waiting for the old track to reach that place (at most 12 s while it moves); then the stinger and the new track
//!    are let go;
//! 6. waiting for the new track to move (at most 12 s); then the old track is stopped;
//! 7. waiting for the stinger to end;
//! 8. playing;
//! 9. a theme change's delay, counted in frames.
//!
//! What the exe hands FMOD is asked of the host through [`MusicHost`]: the theme's events, their state, place, sync
//! points, pause, start, stop and volume. The track's own sound (its layers along `music_state`) is the host's.
//!
//! Left out: `Restart` (slot 4, 0x005C4060), which reloads the theme after a load only when its project file now
//! resolves to another one (`HasProjectFileChanged` 0x005C0D50): the install's files do not change while the game runs.
//! The volume and pitch of the `music` category (`UpdateVolumeAndPitch` 0x005C3E60 reads them from the category table)
//! and the options' music volume are the host's mixer's, which lays them on every music voice; the theme gives the host
//! only its own fade of the playing track ([`MusicHost::set_volume`]).

mod host;
mod theme;
mod transitions;

#[cfg(test)]
mod tests;

pub use host::{
    COMBAT, DEATH, EventState, MAIN, MusicEvent, MusicHost, SYNC_LEAD_MS, SYNC_WINDOW_MS, THEME_CHANGE_FRAMES,
    ThemeState, sync_point,
};
pub use theme::Theme;
