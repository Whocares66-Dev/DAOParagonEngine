//! Sound and music: the sounds the scripts ask the host for, kept on their objects, and the music's volume.

use crate::math::Vec3;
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
    Play { event: String, area: u32, position: Vec3 },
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

/// The character `PlayGUISound`'s argument is cut at (`PUSH 0x20` at 0x0051BBA0, `std::wstring::find` from 0).
const PLAY_GUI_SOUND_SEPARATOR: char = '\u{20}';

/// `GuiFSCommand::PlayGUISound` 0x0051BB60, a movie's "<row of sound_gui> <column>": the row and the column it hands
/// `GUI::GUIManager::PlayGUISound` (0x00522C30), which is always called. The argument is not trimmed: it is cut at its
/// first space (0x0051BBAE); the row is the text before it as `ForScript_StringToInt` reads it (`wcstol` base 0,
/// 0x004C0950: leading blanks skipped, the base from the prefix, the rest ignored, 0 for no digits), and the column the
/// text after it (`substr(pos + 1)`, 0x0051BBE5). With no space the find answers npos: the row is read from the whole
/// argument, and npos + 1 wraps to 0, so the column is the whole argument too.
pub fn gui_fs_command_play_gui_sound(args: &str) -> (i32, &str) {
    match args.split_once(PLAY_GUI_SOUND_SEPARATOR) {
        Some((row, column)) => (crate::vm::strings::wcstol(row), column),
        None => (crate::vm::strings::wcstol(args), args),
    }
}

/// The character `StopGUISound`'s argument is cut at (`PUSH 0x20` at 0x0051BC90, `std::wstring::find` from 0).
const STOP_GUI_SOUND_SEPARATOR: char = '\u{20}';

/// `GuiFSCommand::StopGUISound` 0x0051BC50, a movie's "<row of sound_gui> <column>": the row and the column it hands
/// `GUI::GUIManager::StopGUISound` (0x00522DC0, called at 0x0051BCEC whatever the argument), read as `PlayGUISound`'s are.
/// The argument is not trimmed: it is cut at its first space (0x0051BC9E); the row is the text before it as
/// `ForScript_StringToInt` reads it (`wcstol` base 0, 0x004C0950), and the column the text after it (`substr(pos + 1)`,
/// 0x0051BCD5). With no space the find answers npos: the row is read from the whole argument, and npos + 1 wraps to 0, so
/// the column is the whole argument too.
pub fn gui_fs_command_stop_gui_sound(args: &str) -> (i32, &str) {
    match args.split_once(STOP_GUI_SOUND_SEPARATOR) {
        Some((row, column)) => (crate::vm::strings::wcstol(row), column),
        None => (crate::vm::strings::wcstol(args), args),
    }
}

/// `GuiFSCommand::PlaySound` 0x0051D300, a movie's "<event path>": the event `GUI::GUIManager::PlaySound` (0x00522BF0)
/// plays, as the backend's `ForScript_PlaySound` (0x005BC7F0) is called with it, no position and no settings (2-D). The
/// whole argument is the path, not trimmed and not cut (0x0051D32E to 0x0051D36E); an empty one plays nothing, the backend
/// returning before it makes an instance (0x005BC819). None is that nothing.
pub fn gui_fs_command_play_sound(args: &str) -> Option<&str> {
    (!args.is_empty()).then_some(args)
}

/// A sound object's Active (+0x4A0, the template's `Active`, saved) and playing (+0x4A1) flags,
/// keys in its `Object.state`. Active is taken as 1 where the host gives none.
pub const SOUND_ACTIVE: &str = "sound_active";
pub const SOUND_PLAYING: &str = "sound_playing";
/// A trigger that is a music-volume trigger (`CCTriggerAudioMusicVolume`), where the host says
/// so (1), and its music state (+0x510), keys in its `Object.state`.
pub const MUSIC_VOLUME_TRIGGER: &str = "music_volume_trigger";
pub const MUSIC_VOLUME_STATE: &str = "music_volume_state";

impl crate::world::Object {
    /// A sound object's Active flag ([`SOUND_ACTIVE`]): 1 where none is given, as the constructor (0x007C1F10) leaves it.
    pub fn sound_active(&self) -> bool {
        self.state.get(SOUND_ACTIVE).is_none_or(|&a| a != 0)
    }

    /// A sound object's playing flag ([`SOUND_PLAYING`]): clear where none is given, as the constructor leaves it.
    pub fn sound_playing(&self) -> bool {
        self.state.get(SOUND_PLAYING).is_some_and(|&p| p != 0)
    }

    /// A sound object's two flags written: Active and playing.
    pub fn set_sound_flags(&mut self, active: bool, playing: bool) {
        self.state.insert(SOUND_ACTIVE, active.into());
        self.state.insert(SOUND_PLAYING, playing.into());
    }
}

impl crate::World {
    /// The sound object `id` of `area`, while it is one: an area's own sound list's objects are the area's
    /// (`CCArea::ReadSoundList` 0x0067DA40, `area_rules::add_sound`), and a world made again by a load holds other objects
    /// under the ids, which are left alone.
    pub fn sound_object_mut(&mut self, id: u32, area: u32) -> Option<&mut crate::world::Object> {
        self.get_mut(id)
            .filter(|o| o.kind == ObjectType::Sound && o.area == area)
    }
}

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
                // ActivateSoundByTag (0x0065D0C0 over `CCArea::ActivateSoundByTag` 0x0067C230 and
                // `SetActive` 0x007C2190): each sound object of the tag in the controlled creature's
                // area (the area's own list, whose objects its load makes: `area_rules::add_sound`)
                // given Active, any non-zero as 1, and played or stopped where that changes it; the
                // same value again restarts nothing. Sound objects of other areas are not touched.
                let tag = m.pop_string()?;
                let active = m.pop_int()? != 0;
                for id in self.in_players_area(ObjectType::Sound, &tag) {
                    let Some(x) = self.world.get_mut(id) else { continue };
                    if x.sound_active() == active {
                        continue;
                    }
                    x.set_sound_flags(active, active);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// `GuiFSCommand::PlayGUISound` 0x0051BB60 cuts at the first space (0x0051BBAE): the row before it, the column all of
    /// what follows (`substr(pos + 1)`, 0x0051BBE5), later spaces and all.
    #[test]
    fn play_gui_sound_0x0051bb60_cuts_at_the_first_space() {
        assert_eq!(gui_fs_command_play_gui_sound("43 Click"), (43, "Click"));
        assert_eq!(gui_fs_command_play_gui_sound("7 Click Two "), (7, "Click Two "));
        assert_eq!(gui_fs_command_play_gui_sound("7  Click"), (7, " Click"));
        let cut = format!("5{PLAY_GUI_SOUND_SEPARATOR}Open");
        assert_eq!(gui_fs_command_play_gui_sound(&cut), (5, "Open"));
        // A tab is not the cut: the row reads up to it, the column is the whole argument (no space).
        assert_eq!(gui_fs_command_play_gui_sound("5\tOpen"), (5, "5\tOpen"));
    }

    /// The row is `ForScript_StringToInt`'s (0x004C0950, `wcstol` base 0): the base from the prefix, a sign, the rest
    /// ignored, 0 for no digits; the command is handed on all the same.
    #[test]
    fn play_gui_sound_0x0051bb60_reads_the_row_as_wcstol_base_0() {
        assert_eq!(gui_fs_command_play_gui_sound("0x10 Click"), (16, "Click"));
        assert_eq!(gui_fs_command_play_gui_sound("010 Click"), (8, "Click"));
        assert_eq!(gui_fs_command_play_gui_sound("-3 Click"), (-3, "Click"));
        assert_eq!(gui_fs_command_play_gui_sound("12z Click"), (12, "Click"));
        assert_eq!(gui_fs_command_play_gui_sound("abc Click"), (0, "Click"));
    }

    /// The argument is not trimmed first: a leading space is the first space (position 0), so the row is read from the
    /// empty text (0) and the column is the rest.
    #[test]
    fn play_gui_sound_0x0051bb60_does_not_trim_the_argument() {
        assert_eq!(gui_fs_command_play_gui_sound(" 43 Click"), (0, "43 Click"));
        assert_eq!(gui_fs_command_play_gui_sound("43 "), (43, ""));
    }

    /// No space: `find` answers npos, the row is read from the whole argument and npos + 1 wraps to 0 (0x0051BBD6), so
    /// the column is the whole argument too.
    #[test]
    fn play_gui_sound_0x0051bb60_without_a_space_uses_the_whole_argument_for_both() {
        assert_eq!(gui_fs_command_play_gui_sound("43"), (43, "43"));
        assert_eq!(gui_fs_command_play_gui_sound("Click"), (0, "Click"));
        assert_eq!(gui_fs_command_play_gui_sound(""), (0, ""));
    }

    /// `GUIManager::PlayGUISound` (0x00522C30) is called on every path (0x0051BBFC): every argument gives a row and a
    /// column, a negative row included (the callee is what drops it).
    #[test]
    fn play_gui_sound_0x0051bb60_always_hands_a_row_and_column_on() {
        assert_eq!(gui_fs_command_play_gui_sound("-1 Click"), (-1, "Click"));
        assert_eq!(gui_fs_command_play_gui_sound(" "), (0, ""));
        assert_eq!(gui_fs_command_play_gui_sound("  "), (0, " "));
    }

    /// `GuiFSCommand::PlaySound` 0x0051D300 hands the whole argument on as the event's path, exactly as sent: not trimmed,
    /// not cut at a space (0x0051D32E to 0x0051D36E).
    #[test]
    fn play_sound_0x0051d300_plays_the_whole_argument_untrimmed() {
        assert_eq!(gui_fs_command_play_sound("gui/click"), Some("gui/click"));
        assert_eq!(gui_fs_command_play_sound(" gui/click "), Some(" gui/click "));
        assert_eq!(gui_fs_command_play_sound("gui/a b"), Some("gui/a b"));
        assert_eq!(gui_fs_command_play_sound("\tgui/click\n"), Some("\tgui/click\n"));
    }

    /// The event plays in 2-D, with no settings: `GUIManager::PlaySound` passes 0 for the position, the flag and the
    /// settings (0x00522BF4 to 0x00522BFA), so the path is all that is handed on (no row or column read from it).
    #[test]
    fn play_sound_0x0051d300_hands_on_only_the_path() {
        assert_eq!(gui_fs_command_play_sound("43 Click"), Some("43 Click"));
        assert_eq!(gui_fs_command_play_sound("0"), Some("0"));
    }

    /// An empty argument plays nothing: the backend returns before it makes an instance (0x005BC819); a blank one is not
    /// empty and is handed on.
    #[test]
    fn play_sound_0x0051d300_with_an_empty_argument_plays_nothing() {
        assert_eq!(gui_fs_command_play_sound(""), None);
        assert_eq!(gui_fs_command_play_sound(" "), Some(" "));
    }

    /// `GuiFSCommand::StopGUISound` 0x0051BC50 cuts at the first space (0x0051BC9E): the row before it, the column all of
    /// what follows (`substr(pos + 1)`, 0x0051BCD5), later spaces and all.
    #[test]
    fn stop_gui_sound_0x0051bc50_cuts_at_the_first_space() {
        assert_eq!(gui_fs_command_stop_gui_sound("43 Click"), (43, "Click"));
        assert_eq!(gui_fs_command_stop_gui_sound("7 Click Two "), (7, "Click Two "));
        let cut = format!("5{STOP_GUI_SOUND_SEPARATOR}Open");
        assert_eq!(gui_fs_command_stop_gui_sound(&cut), (5, "Open"));
    }

    /// The argument is not trimmed first: a leading space is the cut (row 0), and a second space stays in the column.
    #[test]
    fn stop_gui_sound_0x0051bc50_does_not_trim_the_argument() {
        assert_eq!(gui_fs_command_stop_gui_sound(" 43 Click"), (0, "43 Click"));
        assert_eq!(gui_fs_command_stop_gui_sound("7  Click"), (7, " Click"));
        assert_eq!(gui_fs_command_stop_gui_sound("43 "), (43, ""));
    }

    /// The row is `ForScript_StringToInt`'s (0x004C0950, `wcstol` base 0): leading blanks skipped, the base from the
    /// prefix, a sign, the rest ignored, 0 for no digits.
    #[test]
    fn stop_gui_sound_0x0051bc50_reads_the_row_as_wcstol_base_0() {
        assert_eq!(gui_fs_command_stop_gui_sound("0x10 Click"), (16, "Click"));
        assert_eq!(gui_fs_command_stop_gui_sound("010 Click"), (8, "Click"));
        assert_eq!(gui_fs_command_stop_gui_sound("-3 Click"), (-3, "Click"));
        assert_eq!(gui_fs_command_stop_gui_sound("12z Click"), (12, "Click"));
        assert_eq!(gui_fs_command_stop_gui_sound("abc Click"), (0, "Click"));
        assert_eq!(gui_fs_command_stop_gui_sound("\t9 Click"), (9, "Click"));
    }

    /// Only the space (0x20) cuts: a tab does not, so with no space the column is the whole argument.
    #[test]
    fn stop_gui_sound_0x0051bc50_cuts_only_at_a_space() {
        assert_eq!(gui_fs_command_stop_gui_sound("5\tOpen"), (5, "5\tOpen"));
    }

    /// No space: `find` answers npos, the row is read from the whole argument and npos + 1 wraps to 0 (0x0051BCC6), so
    /// the column is the whole argument too.
    #[test]
    fn stop_gui_sound_0x0051bc50_without_a_space_uses_the_whole_argument_for_both() {
        assert_eq!(gui_fs_command_stop_gui_sound("43"), (43, "43"));
        assert_eq!(gui_fs_command_stop_gui_sound("Click"), (0, "Click"));
        assert_eq!(gui_fs_command_stop_gui_sound(""), (0, ""));
    }

    /// `GUIManager::StopGUISound` (0x00522DC0) is called on every path (0x0051BCEC): every argument gives a row and a
    /// column, a negative row and an empty column included (the callee is what drops a negative row).
    #[test]
    fn stop_gui_sound_0x0051bc50_always_hands_a_row_and_column_on() {
        assert_eq!(gui_fs_command_stop_gui_sound("-1 Click"), (-1, "Click"));
        assert_eq!(gui_fs_command_stop_gui_sound("0 "), (0, ""));
        assert_eq!(gui_fs_command_stop_gui_sound(" "), (0, ""));
        assert_eq!(gui_fs_command_stop_gui_sound("  "), (0, " "));
    }
}
