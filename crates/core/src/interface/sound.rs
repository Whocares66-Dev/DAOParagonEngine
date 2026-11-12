//! Sound and music: the sounds the scripts ask the host for, kept on their objects, and the music's volume.

use crate::vm::commands::{
    ACTIVATE_SOUND_BY_TAG, PLAY_SOUND, PLAY_SOUND_OBJECT, PLAY_SOUND_SET, SET_MUSIC_INTENSITY,
    SET_MUSIC_VOLUME_STATE_BY_TAG, STOP_SOUND, STOP_SOUND_OBJECT,
};
use crate::vm::functions::Functions;
use crate::vm::machine::Machine;
use crate::world::ObjectType;

/// A sound function's request for the host's audio (DAOLib dev/script_commands/sounds.md),
/// queued in `Interface::sounds` in the order made; the host takes them.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundRequest {
    /// `PlayGUISound(row, column)` (`GUI::GUIManager::PlayGUISound`, called with the row and "Click" by `CCParty::SetSelection`
    /// 0x006368F0, row 0x2B (the push at 0x006368F0's click branch), when its selection took a creature and its click argument is 1): a row of
    /// `sound_gui` and a column, which the host's interface sounds play as a movie's `PlayGUISound` is.
    Gui { row: i32, column: &'static str },
    /// PlaySound (0x0065CEB0): an FMOD event path started once at the position its object had at
    /// the call (it does not follow the object); an unknown event fails silently.
    Play {
        event: String,
        area: u32,
        position: [f32; 3],
    },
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
    /// play as the backend does (0x006B5740): see `Interface::sounds`.
    SoundSet {
        creature: u32,
        entry: i32,
        probability: f32,
        /// The backend's force argument (0x006B5740's third): the script command's and the party picker's are 0, the GUI's
        /// test is 1. The backend also forces entry 18 (COMBAT DEATH) itself (0x006B578A).
        force: bool,
    },
}

/// A sound object's Active (+0x4A0, the template's `Active`, saved) and playing (+0x4A1) flags,
/// keys in its `Object.state`. Active is taken as 1 where the host gives none.
pub const SOUND_ACTIVE: &str = "sound_active";
pub const SOUND_PLAYING: &str = "sound_playing";
/// A trigger that is a music-volume trigger (`CCTriggerAudioMusicVolume`), where the host says
/// so (1), and its music state (+0x510), keys in its `Object.state`.
pub const MUSIC_VOLUME_TRIGGER: &str = "music_volume_trigger";
pub const MUSIC_VOLUME_STATE: &str = "music_volume_state";

/// The sound functions `sound_function` answers.
pub(super) const SOUNDS: &[u16] = &[
    PLAY_SOUND,
    STOP_SOUND,
    PLAY_SOUND_OBJECT,
    STOP_SOUND_OBJECT,
    SET_MUSIC_INTENSITY,
    ACTIVATE_SOUND_BY_TAG,
    SET_MUSIC_VOLUME_STATE_BY_TAG,
    PLAY_SOUND_SET,
];

impl Functions<'_> {
    /// A sound function (DAOLib dev/script_commands/sounds.md): what it changes kept on the
    /// objects, what the audio should do queued for the host (`Interface::sounds`). None fails the
    /// script.
    pub(super) fn sound_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let mut queue = Vec::new();
        match command {
            PLAY_SOUND => {
                // PlaySound: at the object's position now; nothing for no object, an area, the
                // module or the party (not CCObjects), or an empty name.
                let o = m.pop_object()?;
                let event = m.pop_string()?.to_string();
                if let Some(x) = self
                    .world
                    .get(o)
                    .filter(|x| !matches!(x.kind, ObjectType::Area | ObjectType::Module | ObjectType::Party))
                    && !event.is_empty()
                {
                    queue.push(SoundRequest::Play {
                        event,
                        area: x.area,
                        position: x.position,
                    });
                }
            }
            STOP_SOUND => {
                let event = m.pop_string()?.to_string();
                queue.push(SoundRequest::Stop { event });
            }
            PLAY_SOUND_OBJECT | STOP_SOUND_OBJECT => {
                // PlaySoundObject (0x0065BD40, ForScript_PlaySoundObject 0x007C20F0), StopSoundObject (0x0065BD90, ForScript_StopSoundObject 0x007C1FF0; both act on the object's event instance only where it has one, the host's): a sound object's
                // playing flag, its Active left as it is (so not saved as on; and an Active sound
                // stopped this way the sound object's tick may start again: the host's).
                let o = m.pop_object()?;
                let play = command == PLAY_SOUND_OBJECT;
                if let Some(x) = self.world.get_mut(o).filter(|x| x.kind == ObjectType::Sound) {
                    x.state.insert(SOUND_PLAYING, play.into());
                    queue.push(if play {
                        SoundRequest::StartObject(o)
                    } else {
                        SoundRequest::StopObject(o)
                    });
                }
            }
            SET_MUSIC_INTENSITY => {
                let intensity = m.pop_int()?;
                queue.push(SoundRequest::MusicIntensity(intensity as f32));
            }
            ACTIVATE_SOUND_BY_TAG => {
                // ActivateSoundByTag (0x0065D0C0 over 0x007C2190): each sound object of the tag in
                // the controlled creature's area given Active, any non-zero as 1, and played or
                // stopped where that changes it; the same value again restarts nothing. Sound
                // objects of other areas are not touched.
                let tag = m.pop_string()?;
                let active = m.pop_int()? != 0;
                for id in self.in_players_area(ObjectType::Sound, &tag) {
                    let Some(x) = self.world.get_mut(id) else { continue };
                    if (x.state.get(SOUND_ACTIVE).copied().unwrap_or(1) != 0) == active {
                        continue;
                    }
                    x.state.insert(SOUND_ACTIVE, active.into());
                    x.state.insert(SOUND_PLAYING, active.into());
                    queue.push(SoundRequest::ActivateObject { object: id, active });
                }
            }
            SET_MUSIC_VOLUME_STATE_BY_TAG => {
                // SetMusicVolumeStateByTag (0x0065D1B0 over 0x00799350): each music-volume
                // trigger of the tag in the controlled creature's area given the state, unchecked.
                let tag = m.pop_string()?;
                let state = m.pop_int()?;
                for id in self.in_players_area(ObjectType::Trigger, &tag) {
                    let Some(x) = self.world.get_mut(id) else { continue };
                    if x.state.get(MUSIC_VOLUME_TRIGGER).copied().unwrap_or(0) == 0 {
                        continue;
                    }
                    x.state.insert(MUSIC_VOLUME_STATE, state);
                    queue.push(SoundRequest::MusicVolumeState { trigger: id, state });
                }
            }
            _ => {
                // PlaySoundSet (0x006624C0): a creature alone; fProbabilityOverride 0 for the
                // tables' probability. Whether a GUI stage's stand-in speaks it instead is the
                // host's.
                let o = m.pop_object()?;
                let entry = m.pop_int()?;
                let probability = m.pop_float()?;
                if self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
                    queue.push(SoundRequest::SoundSet {
                        creature: o,
                        entry,
                        probability,
                        force: false,
                    });
                }
            }
        }
        self.world.interface.sounds.extend(queue);
        Ok(())
    }
}
