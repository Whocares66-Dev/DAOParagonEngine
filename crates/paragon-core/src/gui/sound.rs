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
    /// SetMusicIntensity (0x0065D070): the music event's parameter (its +0x8C), the transition 0;
    /// nothing where no music event plays. SetMusicVolumeStateByTag writes the same parameter;
    /// the last writer wins.
    MusicIntensity(f32),
    /// SetMusicVolumeStateByTag (0x0065D1B0): a music-volume trigger's state changed; applied
    /// to the music event at once (with the trigger's transition) only while the player is in
    /// the trigger, else when the player enters it.
    MusicVolumeState { trigger: u32, state: i32 },
    /// A sound object's event started (again, if it plays: no check), at its position with its
    /// area's reverb there (PlaySoundObject); its playing flag (+0x4A1) set, its Active left;
    /// nothing where it has no event instance (not in the world).
    StartObject(u32),
    /// A sound object's event stopped (StopSoundObject): its playing flag cleared, its Active left.
    StopObject(u32),
    /// A sound object given Active (ActivateSoundByTag, `SetActive` 0x007C2190), which went from
    /// the other value: stored, and played or stopped with it.
    ActivateObject { object: u32, active: bool },
    /// PlaySoundSet (0x006624C0): a line of a creature's soundset, for the host to choose and
    /// play as the backend does (0x006B5740): see [`SoundRequest`].
    SoundSet {
        creature: u32,
        entry: i32,
        probability: f32,
        /// The backend's force argument (0x006B5740's third): the script command's and the party picker's are 0, the
        /// GUI's test is 1. The backend also forces entry 18 (COMBAT DEATH) itself (0x006B578A).
        force: bool,
    },
}

#[cfg(test)]
mod script_tests;
