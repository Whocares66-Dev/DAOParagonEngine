//! Sound and music: the sounds the scripts ask the host for, kept on their objects, and the music's volume.

use crate::math::Vec3;

mod movie;
mod objects;

pub use movie::{
    gui_fs_command_play_gui_sound, gui_fs_command_play_sound, gui_fs_command_stop_gui_sound, play_gui_sound,
};

/// A sound function's request for the host's audio (DAOLib dev/script_commands/sounds.md), told to it in the order made
/// ([`crate::world::World::tell`]). A soundset line ([`SoundRequest::SoundSet`]) is chosen by the host as the exe's
/// backend does (0x006B5740, sounds.md): COMBAT DEATH (18) forced, any other not while the creature speaks; the
/// creature's soundset's `sst_<name>` Count by entry and `sse_<name>` StrID at row entry*100 + variation, a shuffle bag
/// per soundset and entry when Count > 1; the probability the override where not 0, else ss_types' Probability (times
/// ss_probabilitymodif's at the Count where BUseProbablityModifier is set), played when at least (rand(100) + 1) / 100.
#[derive(Clone, Debug, PartialEq, bevy_ecs::message::Message)]
pub enum SoundRequest {
    /// `PlayGUISound(row, column)` (`GUI::GUIManager::PlayGUISound`, called with the row and "Click" by
    /// `CCParty::SetSelection` 0x006368F0, row 0x2B (the push at 0x006368F0's click branch), when its selection took a
    /// creature and its click argument is 1): a row of `sound_gui` and a column, which the host's interface sounds play
    /// as a movie's `PlayGUISound` is.
    Gui { row: i32, column: &'static str },
    /// PlaySound (0x0065CEB0): an FMOD event path started once at the position its object had at
    /// the call (it does not follow the object); an unknown event fails silently.
    Play { event: String, area: u32, position: Vec3 },
    /// An engine event started by `ForScript_PlaySound(path, 0, 0, 0)` (0x005BC7F0) with no object and no place, so 2-D
    /// at the listener: the movie's ducking event (`ForScript_PlayMovie` 0x006DC680, the CALL at 0x006DC6FD).
    Engine(&'static str),
    /// StopSound (0x00651190): every instance PlaySound started whose full path (the event's group
    /// path and name) equals it, exactly; a sound object's own event is not among them.
    Stop { event: String },
    /// `SoundManager::SetMusicIntensity(state, delay)` (0x005B6E80): the music's `music_state` after the delay, nothing
    /// where no music event plays; the last writer wins. Asked by SetMusicIntensity (0x0065D070, no delay) and by a
    /// music-volume trigger's enter and exit (`CCTriggerAudioMusicVolume::OnEnter` 0x00799380, `OnExit` 0x00799A80),
    /// whether the controlled creature crossed it, the selection changed or a script set its state by tag.
    MusicIntensity(crate::audio::music_volume_trigger::MusicStateOrder),
    /// A cut's skip with no marker left (`CutscenePlayer::SeekToNextSkipMarker` 0x007CF2E0): the music's
    /// `ReturnToMainIfFlagged` (0x005B73F0).
    MusicReturnToMain,
    /// A sound object's event started (again, if it plays: no check), at its position with its
    /// area's reverb there (PlaySoundObject); its playing flag (+0x4A1) set, its Active left;
    /// nothing where it has no event instance (not in the world).
    StartObject(u32),
    /// A sound object's event stopped (StopSoundObject): its playing flag cleared, its Active left.
    StopObject(u32),
    /// PlaySoundSet (0x006624C0): a line of a creature's soundset, for the host to choose and
    /// play as the backend does (0x006B5740): see [`SoundRequest`].
    SoundSet {
        creature: u32,
        /// The creature's sound set as the call reads it (+0x96C, 0x006B57BC), whatever a later `SetSoundSet` makes it.
        set: String,
        entry: i32,
        probability: f32,
        /// The backend's force argument (0x006B5740's third): the script command's and the party picker's are 0, the
        /// GUI's test is 1. The backend also forces entry 18 (COMBAT DEATH) itself (0x006B578A).
        force: bool,
    },
    /// A sound set's project loaded or let go (`SetSoundSet` 0x006BD0E0, a creature's destructor 0x006BB3E4), in the one
    /// stream with the sound sets' lines, so each line is chosen with the projects as its call found them.
    Project(crate::audio::sound_set::ProjectStep),
}

#[cfg(test)]
mod script_tests;
