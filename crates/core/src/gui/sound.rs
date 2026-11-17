//! Sound and music: the sounds the scripts ask the host for, kept on their objects, and the music's volume.

use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ACTIVATE_SOUND_BY_TAG, PLAY_SOUND, PLAY_SOUND_OBJECT, PLAY_SOUND_SET, SET_MUSIC_INTENSITY,
    SET_MUSIC_VOLUME_STATE_BY_TAG, STOP_SOUND, STOP_SOUND_OBJECT,
};
use crate::scripting::machine::Machine;
use crate::world::state::object::ObjectType;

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
    /// An engine event started by `ForScript_PlaySound(path, 0, 0, 0)` (0x005BC7F0) with no object and no place, so 2-D at
    /// the listener: the movie's ducking event (`ForScript_PlayMovie` 0x006DC680, the CALL at 0x006DC6FD).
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
        Some((row, column)) => (crate::scripting::strings::wcstol(row), column),
        None => (crate::scripting::strings::wcstol(args), args),
    }
}

/// The row of `sound_gui` `GUIManager::PlayGUISound` (0x00522C30) asks for where the row it was given has no sound in the
/// column (`PUSH 0x0` at 0x00522D4E).
pub const PLAY_GUI_SOUND_FALLBACK_ROW: i32 = 0;

/// `GUI::GUIManager::PlayGUISound` (0x00522C30): the FMOD event path an interface sound of `sound_gui` (table 0x98,
/// `GdaStore::FindTable` at 0x00522C8D) plays, by its row's ID and a column; none where nothing plays. A negative row plays
/// nothing (`JL` at 0x00522C6A). The column is trimmed of spaces and tabs at both ends (`ECString::Trim` 0x004C3310 with
/// 0x00ADEE0C, at 0x00522CB9), its A to Z lowered (`String::ToLowerAscii` 0x004C3970) and hashed (0x004C1150) into the
/// column the table's string getter (its slot +0x20, `CALL EDX` at 0x00522CF0) is asked for; a column of only spaces and
/// tabs, the empty one among them, makes the trim's `substr` throw: nothing plays. Where the cell is empty (its length 0,
/// `CMP` at 0x00522D0E: the getter leaves the empty string for a row or cell the table lacks) the same column of
/// [`PLAY_GUI_SOUND_FALLBACK_ROW`] is asked for (0x00522D15 to 0x00522D52), and nothing plays where that is empty too
/// (0x00522D70). The text found is the path as the table holds it, not trimmed, which the backend's `ForScript_PlaySound`
/// (0x005BC7F0, on `SoundManager::Get` 0x005B9020's manager at 0x00522D89) plays with no position and no settings (2-D).
/// `cell`: the table's text at a row ID and a lowered column, none where it has no such row or cell.
///
/// Left: the table store's global and its +4 (0x00C1D090, tested at 0x00522C70 to 0x00522C82) and `FindTable` finding
/// `sound_gui` are the install's, which always has it. The SEH frame, the security cookie and the strings' constructor and
/// destructors (0x004C0D90, 0x004C0DB0) are the compiler's.
pub fn play_gui_sound(row: i32, column: &str, cell: impl Fn(i32, &str) -> Option<String>) -> Option<String> {
    if row < 0 {
        return None;
    }
    let column = crate::trim(column, &crate::SPACE_AND_TAB)?.to_ascii_lowercase();
    let found = |row: i32| cell(row, &column).filter(|path| !path.is_empty());
    found(row).or_else(|| found(PLAY_GUI_SOUND_FALLBACK_ROW))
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
        Some((row, column)) => (crate::scripting::strings::wcstol(row), column),
        None => (crate::scripting::strings::wcstol(args), args),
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

impl crate::world::state::object::Object {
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

impl crate::world::World {
    /// The sound object `id` of `area`, while it is one: an area's own sound list's objects are the area's
    /// (`CCArea::ReadSoundList` 0x0067DA40, `world::area::add_sound`), and a world made again by a load holds other objects
    /// under the ids, which are left alone.
    pub fn sound_object_mut(&mut self, id: u32, area: u32) -> Option<&mut crate::world::state::object::Object> {
        self.get_mut(id)
            .filter(|o| o.kind == ObjectType::Sound && o.area == area)
    }
}

/// The sound functions `sound_function` answers.
pub(crate) const SOUNDS: &[u16] = &[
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
    pub(crate) fn sound_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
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
                // area (the area's own list, whose objects its load makes: `world::area::add_sound`)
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
                // PLAYSOUNDSET 0x006624C0: the probability is popped for more than 2 arguments alone, else it stays 0.0
                // (`00662557 CMP dword ptr [ESP+0x4C],0x2 / JLE`).
                let probability = if args > 2 { m.pop_float()? } else { 0.0 };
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
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use std::cell::RefCell;
    use std::sync::Arc;

    /// A script of `ops` then `Retn` run on `world`: the stack after, or the script's error.
    fn run_script(world: &mut World, mut ops: Vec<Op>) -> Result<Vec<Value>, String> {
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine.run(&script, &mut Functions::new(world));
        result.map(|_| machine.stack().to_vec()).map_err(|e| e.to_string())
    }

    fn text(t: &str) -> Op {
        Op::Const(Value::String(Arc::from(t)))
    }

    fn stop_sound() -> Op {
        Op::Action {
            command: STOP_SOUND,
            args: 1,
        }
    }

    fn play_sound_object() -> Op {
        Op::Action {
            command: PLAY_SOUND_OBJECT,
            args: 1,
        }
    }

    /// A world with one area and a sound object in it: the world, the area, the sound object.
    fn sound_world() -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
        let sound = world.add(ObjectType::Sound, "fire", "fire", area, Vec3::ZERO);
        (world, area, sound)
    }

    /// SOUNDOBJECTPLAY (0x0065BD40) pops its one object (0x0065BD4B).
    #[test]
    fn soundobjectplay_0x0065bd40_pops_one_object() {
        let (mut world, _, sound) = sound_world();
        let stack = run_script(
            &mut world,
            vec![
                Op::Const(Value::Int(4)),
                Op::Const(Value::Object(sound)),
                play_sound_object(),
            ],
        )
        .unwrap();
        assert_eq!(stack, [Value::Int(4)]);
    }

    /// A sound object is handed to `ForScript_PlaySoundObject` (0x0065BD7F): the host is asked to start it, once per call.
    #[test]
    fn soundobjectplay_0x0065bd40_starts_a_sound_object() {
        let (mut world, _, sound) = sound_world();
        run_script(
            &mut world,
            vec![
                Op::Const(Value::Object(sound)),
                play_sound_object(),
                Op::Const(Value::Object(sound)),
                play_sound_object(),
            ],
        )
        .unwrap();
        assert_eq!(
            world.interface.sounds,
            [SoundRequest::StartObject(sound), SoundRequest::StartObject(sound)]
        );
    }

    /// A top cell that is not an object fails the pop (0x0065BD52): nothing plays and the script fails (-0x27F).
    #[test]
    fn soundobjectplay_0x0065bd40_fails_the_script_without_an_object() {
        let (mut world, _, _) = sound_world();
        assert!(run_script(&mut world, vec![Op::Const(Value::Int(5)), play_sound_object()]).is_err());
        assert!(run_script(&mut world, vec![text("fire"), play_sound_object()]).is_err());
        assert!(world.interface.sounds.is_empty());
    }

    /// An id with no object plays nothing, and the script goes on (0x0065BD6E).
    #[test]
    fn soundobjectplay_0x0065bd40_no_object_plays_nothing() {
        let (mut world, _, sound) = sound_world();
        let stack = run_script(
            &mut world,
            vec![
                Op::Const(Value::Object(crate::scripting::value::OBJECT_INVALID)),
                play_sound_object(),
                Op::Const(Value::Object(sound + 1000)),
                play_sound_object(),
                Op::Const(Value::Int(1)),
            ],
        )
        .unwrap();
        assert_eq!(stack, [Value::Int(1)]);
        assert!(world.interface.sounds.is_empty());
    }

    /// An object that is not a sound object plays nothing: its cast (slot +0x40) answers null (0x0065BD7B).
    #[test]
    fn soundobjectplay_0x0065bd40_other_kinds_play_nothing() {
        let (mut world, area, _) = sound_world();
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let trigger = world.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        let module = world.module();
        let mut ops = Vec::new();
        for o in [creature, placeable, trigger, area, module] {
            ops.push(Op::Const(Value::Object(o)));
            ops.push(play_sound_object());
        }
        run_script(&mut world, ops).unwrap();
        assert!(world.interface.sounds.is_empty());
        for o in [creature, placeable, trigger, area, module] {
            assert!(!world.get(o).unwrap().state.contains_key(SOUND_PLAYING));
        }
    }

    /// The command answers 0 and pushes nothing, whether or not something played (0x0065BD84).
    #[test]
    fn soundobjectplay_0x0065bd40_pushes_nothing() {
        let (mut world, area, sound) = sound_world();
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for o in [sound, creature, crate::scripting::value::OBJECT_INVALID] {
            let stack = run_script(&mut world, vec![Op::Const(Value::Object(o)), play_sound_object()]).unwrap();
            assert!(stack.is_empty(), "{o}");
        }
    }

    /// The play leaves Active (+0x4A0) as it was: `ForScript_PlaySoundObject` (0x007C20F0) writes the playing flag alone.
    #[test]
    fn soundobjectplay_0x0065bd40_leaves_active_as_it_was() {
        let (mut world, _, sound) = sound_world();
        world.get_mut(sound).unwrap().set_sound_flags(false, false);
        run_script(&mut world, vec![Op::Const(Value::Object(sound)), play_sound_object()]).unwrap();
        assert!(!world.get(sound).unwrap().sound_active());
        let (mut world, _, sound) = sound_world();
        run_script(&mut world, vec![Op::Const(Value::Object(sound)), play_sound_object()]).unwrap();
        assert!(!world.get(sound).unwrap().state.contains_key(SOUND_ACTIVE));
    }

    /// ACTIVATE_SOUND_BY_TAG (0x0065D0C0) with `active` and `tag`: the int pushed first, the tag last (popped first).
    fn activate(active: i32, tag: &str) -> Vec<Op> {
        vec![
            Op::Const(Value::Int(active)),
            text(tag),
            Op::Action {
                command: ACTIVATE_SOUND_BY_TAG,
                args: 2,
            },
        ]
    }

    /// A world whose controlled creature (the hero, selected) stands in an area: the world and the area.
    fn controlled_world() -> (World, u32) {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
        world.get_mut(hero).unwrap().area = area;
        world.party_state.selection = vec![hero];
        (world, area)
    }

    /// A sound object of `tag` in `area` with its Active and playing flags.
    fn sound_in(world: &mut World, area: u32, tag: &str, active: bool) -> u32 {
        let o = world.add(ObjectType::Sound, tag, tag, area, Vec3::ZERO);
        world.get_mut(o).unwrap().set_sound_flags(active, active);
        o
    }

    fn flags(world: &World, o: u32) -> (bool, bool) {
        let x = world.get(o).unwrap();
        (x.sound_active(), x.sound_playing())
    }

    /// The tag is popped first: a top cell that is not a string fails the script (0x0065D111, -0x27F), nothing touched.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_fails_the_script_without_a_tag() {
        let (mut world, area) = controlled_world();
        let fire = sound_in(&mut world, area, "fire", true);
        let ops = vec![
            text("fire"),
            Op::Const(Value::Int(0)),
            Op::Action {
                command: ACTIVATE_SOUND_BY_TAG,
                args: 2,
            },
        ];
        assert!(run_script(&mut world, ops).is_err());
        assert!(world.interface.sounds.is_empty());
        assert_eq!(flags(&world, fire), (true, true));
    }

    /// The int is popped second: a cell under the tag that is not an int fails the script (0x0065D13D), nothing touched.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_fails_the_script_without_an_int() {
        let (mut world, area) = controlled_world();
        let fire = sound_in(&mut world, area, "fire", true);
        let ops = vec![
            Op::Const(Value::Float(0.0)),
            text("fire"),
            Op::Action {
                command: ACTIVATE_SOUND_BY_TAG,
                args: 2,
            },
        ];
        assert!(run_script(&mut world, ops).is_err());
        assert!(world.interface.sounds.is_empty());
        assert_eq!(flags(&world, fire), (true, true));
    }

    /// Any non-zero int is active (`SETNZ` at 0x0065D167), 0 inactive.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_any_non_zero_is_active() {
        for n in [1, 2, -1, i32::MIN] {
            let (mut world, area) = controlled_world();
            let fire = sound_in(&mut world, area, "fire", false);
            run_script(&mut world, activate(n, "fire")).unwrap();
            assert_eq!(flags(&world, fire), (true, true), "{n}");
            assert_eq!(
                world.interface.sounds,
                [SoundRequest::ActivateObject {
                    object: fire,
                    active: true
                }]
            );
        }
        let (mut world, area) = controlled_world();
        let fire = sound_in(&mut world, area, "fire", true);
        run_script(&mut world, activate(0, "fire")).unwrap();
        assert_eq!(flags(&world, fire), (false, false));
    }

    /// No controlled creature (0x0065D14C): nothing is touched, and the script goes on.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_without_a_controlled_creature_touches_nothing() {
        let (mut world, area) = controlled_world();
        let fire = sound_in(&mut world, area, "fire", true);
        world.party_state.selection.clear();
        let mut ops = activate(0, "fire");
        ops.push(Op::Const(Value::Int(1)));
        assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(1)]);
        assert!(world.interface.sounds.is_empty());
        assert_eq!(flags(&world, fire), (true, true));
    }

    /// Only the controlled creature's area's sound objects (its slot +0xA0's list, +0x694): one of the tag elsewhere stays.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_reaches_only_the_controlled_creatures_area() {
        let (mut world, area) = controlled_world();
        let there = world.add(ObjectType::Area, "there", "there", world.module(), Vec3::ZERO);
        let here = sound_in(&mut world, area, "fire", true);
        let away = sound_in(&mut world, there, "fire", true);
        run_script(&mut world, activate(0, "fire")).unwrap();
        assert_eq!(flags(&world, here), (false, false));
        assert_eq!(flags(&world, away), (true, true));
        assert_eq!(
            world.interface.sounds,
            [SoundRequest::ActivateObject {
                object: here,
                active: false
            }]
        );
    }

    /// The tag is compared exactly (0x004C0DE0 at 0x0067C2A4): case and the whole string count; every match is set.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_sets_every_exact_tag_match() {
        let (mut world, area) = controlled_world();
        let a = sound_in(&mut world, area, "fire", true);
        let b = sound_in(&mut world, area, "fire", true);
        let upper = sound_in(&mut world, area, "Fire", true);
        let longer = sound_in(&mut world, area, "fire2", true);
        let shorter = sound_in(&mut world, area, "fir", true);
        run_script(&mut world, activate(0, "fire")).unwrap();
        assert_eq!((flags(&world, a), flags(&world, b)), ((false, false), (false, false)));
        for o in [upper, longer, shorter] {
            assert_eq!(flags(&world, o), (true, true), "{o}");
        }
        let mut asked: Vec<u32> = world
            .interface
            .sounds
            .iter()
            .map(|r| match r {
                SoundRequest::ActivateObject { object, active: false } => *object,
                other => panic!("{other:?}"),
            })
            .collect();
        asked.sort();
        let mut want = vec![a, b];
        want.sort();
        assert_eq!(asked, want);
    }

    /// The area's list holds sound objects alone (`GetSoundObjectById` 0x005D59B0): other kinds of the tag are not set.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_other_kinds_are_not_touched() {
        let (mut world, area) = controlled_world();
        let mut others = Vec::new();
        for k in [ObjectType::Creature, ObjectType::Placeable, ObjectType::Trigger] {
            let o = world.add(k, "fire", "fire", area, Vec3::ZERO);
            world.get_mut(o).unwrap().set_sound_flags(true, true);
            others.push(o);
        }
        run_script(&mut world, activate(0, "fire")).unwrap();
        assert!(world.interface.sounds.is_empty());
        for o in others {
            assert_eq!(flags(&world, o), (true, true), "{o}");
        }
    }

    /// A changed value (`CMP` at 0x007C2194) is stored, and the object played (0x007C20F0) or stopped (0x007C1FF0) with
    /// it: its playing flag follows and the host is asked.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_a_change_stores_and_plays_or_stops() {
        let (mut world, area) = controlled_world();
        let fire = sound_in(&mut world, area, "fire", false);
        run_script(&mut world, activate(1, "fire")).unwrap();
        assert_eq!(flags(&world, fire), (true, true));
        run_script(&mut world, activate(0, "fire")).unwrap();
        assert_eq!(flags(&world, fire), (false, false));
        assert_eq!(
            world.interface.sounds,
            [
                SoundRequest::ActivateObject {
                    object: fire,
                    active: true
                },
                SoundRequest::ActivateObject {
                    object: fire,
                    active: false
                },
            ]
        );
    }

    /// The same value is nothing (`JZ` 0x007C21B3): no restart, no request, the playing flag as it was. An object given no
    /// Active is active, as the constructor leaves it.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_the_same_value_does_nothing() {
        let (mut world, area) = controlled_world();
        let fire = sound_in(&mut world, area, "fire", true);
        world.get_mut(fire).unwrap().state.insert(SOUND_PLAYING, 0);
        run_script(&mut world, activate(1, "fire")).unwrap();
        assert_eq!(
            flags(&world, fire),
            (true, false),
            "a stopped active object is not restarted"
        );
        let off = sound_in(&mut world, area, "off", false);
        run_script(&mut world, activate(0, "off")).unwrap();
        assert_eq!(flags(&world, off), (false, false));
        let bare = world.add(ObjectType::Sound, "bare", "bare", area, Vec3::ZERO);
        run_script(&mut world, activate(1, "bare")).unwrap();
        assert!(world.interface.sounds.is_empty());
        assert!(!world.get(bare).unwrap().state.contains_key(SOUND_ACTIVE));
    }

    /// The command answers 0 and pushes nothing (0x0065D184), a match or none: `CCArea::ActivateSoundByTag`'s answer is
    /// dropped.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_pushes_nothing() {
        let (mut world, area) = controlled_world();
        sound_in(&mut world, area, "fire", true);
        for tag in ["fire", "none"] {
            let mut ops = vec![Op::Const(Value::Int(9))];
            ops.extend(activate(0, tag));
            assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)], "{tag}");
        }
    }

    /// SET_MUSIC_VOLUME_STATE_BY_TAG (0x0065D1B0) with `state` and `tag`: the int pushed first, the tag last (popped first).
    fn volume_state(state: i32, tag: &str) -> Vec<Op> {
        vec![
            Op::Const(Value::Int(state)),
            text(tag),
            Op::Action {
                command: SET_MUSIC_VOLUME_STATE_BY_TAG,
                args: 2,
            },
        ]
    }

    /// A music-volume trigger of `tag` in `area` (the flag the area's load gives it), its enter state `state`.
    fn music_trigger(world: &mut World, area: u32, tag: &str, state: i32) -> u32 {
        let o = world.add(ObjectType::Trigger, tag, tag, area, Vec3::ZERO);
        let x = world.get_mut(o).unwrap();
        x.state.insert(MUSIC_VOLUME_TRIGGER, 1);
        x.state.insert(MUSIC_VOLUME_STATE, state);
        o
    }

    fn enter_state(world: &World, o: u32) -> Option<i32> {
        world.get(o).unwrap().state.get(MUSIC_VOLUME_STATE).copied()
    }

    /// The tag is popped first: a top cell that is not a string fails the script (0x0065D201, -0x27F), nothing touched.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_fails_the_script_without_a_tag() {
        let (mut world, area) = controlled_world();
        let t = music_trigger(&mut world, area, "mus", 1);
        let ops = vec![
            text("mus"),
            Op::Const(Value::Int(4)),
            Op::Action {
                command: SET_MUSIC_VOLUME_STATE_BY_TAG,
                args: 2,
            },
        ];
        assert!(run_script(&mut world, ops).is_err());
        assert!(world.interface.sounds.is_empty());
        assert_eq!(enter_state(&world, t), Some(1));
    }

    /// The state is popped second: a cell under the tag that is not an int fails the script (0x0065D22D).
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_fails_the_script_without_an_int() {
        let (mut world, area) = controlled_world();
        let t = music_trigger(&mut world, area, "mus", 1);
        let ops = vec![
            Op::Const(Value::Float(4.0)),
            text("mus"),
            Op::Action {
                command: SET_MUSIC_VOLUME_STATE_BY_TAG,
                args: 2,
            },
        ];
        assert!(run_script(&mut world, ops).is_err());
        assert!(world.interface.sounds.is_empty());
        assert_eq!(enter_state(&world, t), Some(1));
    }

    /// No controlled creature (0x0065D23C): nothing is touched, and the script goes on.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_without_a_controlled_creature_touches_nothing() {
        let (mut world, area) = controlled_world();
        let t = music_trigger(&mut world, area, "mus", 1);
        world.party_state.selection.clear();
        let mut ops = volume_state(4, "mus");
        ops.push(Op::Const(Value::Int(1)));
        assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(1)]);
        assert!(world.interface.sounds.is_empty());
        assert_eq!(enter_state(&world, t), Some(1));
    }

    /// Only the controlled creature's area's triggers (its slot +0xA0's list, +0x694): one of the tag elsewhere keeps its
    /// state.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_reaches_only_the_controlled_creatures_area() {
        let (mut world, area) = controlled_world();
        let there = world.add(ObjectType::Area, "there", "there", world.module(), Vec3::ZERO);
        let here = music_trigger(&mut world, area, "mus", 1);
        let away = music_trigger(&mut world, there, "mus", 1);
        run_script(&mut world, volume_state(4, "mus")).unwrap();
        assert_eq!(
            (enter_state(&world, here), enter_state(&world, away)),
            (Some(4), Some(1))
        );
        assert_eq!(
            world.interface.sounds,
            [SoundRequest::MusicVolumeState {
                trigger: here,
                state: 4
            }]
        );
    }

    /// Music-volume triggers alone (slot +0x1DC's cast, 0x0067C357): a plain trigger and other kinds of the tag stay.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_sets_music_volume_triggers_alone() {
        let (mut world, area) = controlled_world();
        let plain = world.add(ObjectType::Trigger, "mus", "mus", area, Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "mus", "mus", area, Vec3::ZERO);
        let sound = world.add(ObjectType::Sound, "mus", "mus", area, Vec3::ZERO);
        for o in [creature, sound] {
            world.get_mut(o).unwrap().state.insert(MUSIC_VOLUME_TRIGGER, 1);
        }
        run_script(&mut world, volume_state(4, "mus")).unwrap();
        assert!(world.interface.sounds.is_empty());
        for o in [plain, creature, sound] {
            assert_eq!(enter_state(&world, o), None, "{o}");
        }
    }

    /// The tag is compared exactly (0x004C0DE0 at 0x0067C364): case and the whole string count; every match is set.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_sets_every_exact_tag_match() {
        let (mut world, area) = controlled_world();
        let a = music_trigger(&mut world, area, "mus", 1);
        let b = music_trigger(&mut world, area, "mus", 2);
        let others = [
            music_trigger(&mut world, area, "Mus", 1),
            music_trigger(&mut world, area, "mus2", 1),
            music_trigger(&mut world, area, "mu", 1),
        ];
        run_script(&mut world, volume_state(4, "mus")).unwrap();
        assert_eq!((enter_state(&world, a), enter_state(&world, b)), (Some(4), Some(4)));
        for o in others {
            assert_eq!(enter_state(&world, o), Some(1), "{o}");
        }
        let mut asked: Vec<u32> = world
            .interface
            .sounds
            .iter()
            .map(|r| match r {
                SoundRequest::MusicVolumeState { trigger, state: 4 } => *trigger,
                other => panic!("{other:?}"),
            })
            .collect();
        asked.sort();
        let mut want = vec![a, b];
        want.sort();
        assert_eq!(asked, want);
    }

    /// The state is stored as popped, unchecked (0x0079935B): negatives and large values, and the same value again, each
    /// stored and told.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_stores_the_state_unchecked_every_time() {
        for n in [-3, 0, 1000] {
            let (mut world, area) = controlled_world();
            let t = music_trigger(&mut world, area, "mus", n);
            run_script(&mut world, volume_state(n, "mus")).unwrap();
            assert_eq!(enter_state(&world, t), Some(n));
            assert_eq!(
                world.interface.sounds,
                [SoundRequest::MusicVolumeState { trigger: t, state: n }],
                "{n}"
            );
        }
    }

    /// `SetEnterState` (0x00799350) on the trigger the request names: the enter state stored always; with the creature
    /// inside (+0x520), the enter slot (0x00799380) at once with the new state and the enter delay; outside, nothing more.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_applies_at_once_only_with_the_creature_inside() {
        let mut t = crate::audio::music_volume_trigger::MusicVolumeTrigger::from_file(1, 0, 500, 0);
        assert_eq!(t.set_state(4), None);
        assert_eq!(t.enter_state, 4);
        t.enter(true);
        let order = t.set_state(6).unwrap();
        assert_eq!((order.state, order.delay_s), (6, t.enter_delay_s));
        assert_eq!(t.enter_state, 6);
        assert!(t.inside);
    }

    /// The command answers 0 and pushes nothing (0x0065D270), a match or none.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_pushes_nothing() {
        let (mut world, area) = controlled_world();
        music_trigger(&mut world, area, "mus", 1);
        for tag in ["mus", "none"] {
            let mut ops = vec![Op::Const(Value::Int(9))];
            ops.extend(volume_state(2, tag));
            assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)], "{tag}");
        }
    }

    fn set_music_intensity() -> Op {
        Op::Action {
            command: SET_MUSIC_INTENSITY,
            args: 1,
        }
    }

    /// MUSIC_SETINTENSITY (0x0065D070): a top cell that is not an int fails the pop (0x0065D082, -0x27F): the script fails
    /// and the music is not asked anything.
    #[test]
    fn music_setintensity_0x0065d070_fails_the_script_without_an_int() {
        let mut world = World::default();
        assert!(run_script(&mut world, vec![text("3"), set_music_intensity()]).is_err());
        assert!(run_script(&mut world, vec![Op::Const(Value::Float(3.0)), set_music_intensity()]).is_err());
        assert!(run_script(&mut world, vec![Op::Const(Value::Object(1)), set_music_intensity()]).is_err());
        assert!(world.interface.sounds.is_empty());
    }

    /// The int becomes the state as a float (`FILD` at 0x0065D0A5, stored at +0x8C by 0x005B6CD0) as it is: no clamp, 0
    /// and negatives kept.
    #[test]
    fn music_setintensity_0x0065d070_hands_the_int_on_as_a_float_unclamped() {
        for n in [3, 0, -2, 100] {
            let mut world = World::default();
            run_script(&mut world, vec![Op::Const(Value::Int(n)), set_music_intensity()]).unwrap();
            assert_eq!(world.interface.sounds, [SoundRequest::MusicIntensity(n as f32)], "{n}");
        }
    }

    /// The state goes with a transition of 0 (`FLDZ` at 0x0065D09C into +0x88): the request is the state alone, and only
    /// the state; no other music request (a region's state, with its delay) is made.
    #[test]
    fn music_setintensity_0x0065d070_asks_the_state_with_no_delay() {
        let mut world = World::default();
        run_script(&mut world, vec![Op::Const(Value::Int(2)), set_music_intensity()]).unwrap();
        assert!(matches!(world.interface.sounds.as_slice(), [SoundRequest::MusicIntensity(s)] if *s == 2.0));
    }

    /// Each call writes the state again (0x005B6CD0 overwrites +0x88 and +0x8C): one request per call, in the script's
    /// order, so the host applying them in order leaves the last.
    #[test]
    fn music_setintensity_0x0065d070_each_call_writes_again_the_last_winning() {
        let mut world = World::default();
        run_script(
            &mut world,
            vec![
                Op::Const(Value::Int(1)),
                set_music_intensity(),
                Op::Const(Value::Int(4)),
                set_music_intensity(),
                Op::Const(Value::Int(1)),
                set_music_intensity(),
            ],
        )
        .unwrap();
        assert_eq!(
            world.interface.sounds,
            [
                SoundRequest::MusicIntensity(1.0),
                SoundRequest::MusicIntensity(4.0),
                SoundRequest::MusicIntensity(1.0),
            ]
        );
    }

    /// The command answers 0 and pushes nothing (0x0065D0B1): what lay under its argument is left as it was.
    #[test]
    fn music_setintensity_0x0065d070_pushes_nothing() {
        let mut world = World::default();
        let stack = run_script(
            &mut world,
            vec![
                Op::Const(Value::Int(9)),
                Op::Const(Value::Int(3)),
                set_music_intensity(),
            ],
        )
        .unwrap();
        assert_eq!(stack, [Value::Int(9)]);
    }

    fn play_sound() -> Op {
        Op::Action {
            command: PLAY_SOUND,
            args: 2,
        }
    }

    /// PLAYSOUND (0x0065CEB0) run on `o` with `event`: the event pushed first, the object last (popped first).
    fn play_on(o: u32, event: &str) -> Vec<Op> {
        vec![text(event), Op::Const(Value::Object(o)), play_sound()]
    }

    /// PLAYSOUND (0x0065CEB0) pops the object first: a top cell that is not an object fails the script (0x0065CF0B,
    /// -0x27F) and nothing plays.
    #[test]
    fn playsound_0x0065ceb0_fails_the_script_without_an_object() {
        let (mut world, _, _) = sound_world();
        let ops = vec![text("amb/fire"), Op::Const(Value::Int(5)), play_sound()];
        assert!(run_script(&mut world, ops).is_err());
        // The string on top where the object should be: the object pop is what fails.
        let (mut world, _, sound) = sound_world();
        let ops = vec![Op::Const(Value::Object(sound)), text("amb/fire"), play_sound()];
        assert!(run_script(&mut world, ops).is_err());
        assert!(world.interface.sounds.is_empty());
    }

    /// The string is popped second: a cell under the object that is not a string fails the script (0x0065CF32, -0x27F).
    #[test]
    fn playsound_0x0065ceb0_fails_the_script_without_a_string() {
        let (mut world, _, sound) = sound_world();
        let ops = vec![Op::Const(Value::Int(5)), Op::Const(Value::Object(sound)), play_sound()];
        assert!(run_script(&mut world, ops).is_err());
        assert!(world.interface.sounds.is_empty());
    }

    /// An id `GetObjectById` (0x005D5BE0) answers null for plays nothing (0x0065CF5E), and the script goes on: an invalid
    /// or unknown id, an area, the module, the party (none of them a CCObject).
    #[test]
    fn playsound_0x0065ceb0_no_object_plays_nothing() {
        let (mut world, area, sound) = sound_world();
        let module = world.module();
        let party = world.party();
        let mut ops = Vec::new();
        for o in [
            crate::scripting::value::OBJECT_INVALID,
            sound + 1000,
            area,
            module,
            party,
        ] {
            ops.extend(play_on(o, "amb/fire"));
        }
        ops.push(Op::Const(Value::Int(1)));
        let stack = run_script(&mut world, ops).unwrap();
        assert_eq!(stack, [Value::Int(1)]);
        assert!(world.interface.sounds.is_empty());
    }

    /// The event plays at the object's position as it is at the call (+0x120..+0x128, 0x0065CF60), in its area: moving
    /// the object after does not move the request.
    #[test]
    fn playsound_0x0065ceb0_plays_at_the_objects_place_at_the_call() {
        let (mut world, area, _) = sound_world();
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 2.0, 3.0));
        run_script(&mut world, play_on(c, "amb/fire")).unwrap();
        world.get_mut(c).unwrap().position = Vec3::new(7.0, 8.0, 9.0);
        assert_eq!(
            world.interface.sounds,
            [SoundRequest::Play {
                event: "amb/fire".into(),
                area,
                position: Vec3::new(1.0, 2.0, 3.0),
            }]
        );
    }

    /// The path goes on as it was popped (not trimmed, not lowered), one play per call in order.
    #[test]
    fn playsound_0x0065ceb0_hands_the_path_on_as_it_is_once_per_call() {
        let (mut world, area, sound) = sound_world();
        let mut ops = play_on(sound, " AMB/Fire\t");
        ops.extend(play_on(sound, "b"));
        ops.extend(play_on(sound, " AMB/Fire\t"));
        run_script(&mut world, ops).unwrap();
        let play = |event: &str| SoundRequest::Play {
            event: event.into(),
            area,
            position: Vec3::ZERO,
        };
        assert_eq!(
            world.interface.sounds,
            [play(" AMB/Fire\t"), play("b"), play(" AMB/Fire\t")]
        );
    }

    /// An empty path plays nothing: `ForScript_PlaySound` returns before it makes an instance (0x005BC819). The command
    /// still succeeds; a blank path is not empty and plays.
    #[test]
    fn playsound_0x0065ceb0_empty_path_plays_nothing() {
        let (mut world, area, sound) = sound_world();
        let mut ops = play_on(sound, "");
        ops.push(Op::Const(Value::Int(1)));
        let stack = run_script(&mut world, ops).unwrap();
        assert_eq!(stack, [Value::Int(1)]);
        assert!(world.interface.sounds.is_empty());
        run_script(&mut world, play_on(sound, " ")).unwrap();
        assert_eq!(
            world.interface.sounds,
            [SoundRequest::Play {
                event: " ".into(),
                area,
                position: Vec3::ZERO,
            }]
        );
    }

    /// Every CCObject plays, whatever its kind: the command tests nothing past `GetObjectById`.
    #[test]
    fn playsound_0x0065ceb0_any_ccobject_plays() {
        let (mut world, area, sound) = sound_world();
        let kinds = [
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Trigger,
            ObjectType::Waypoint,
        ];
        let mut objects = vec![sound];
        for k in kinds {
            objects.push(world.add(k, "o", "o", area, Vec3::ZERO));
        }
        let ops = objects.iter().flat_map(|&o| play_on(o, "e")).collect();
        run_script(&mut world, ops).unwrap();
        assert_eq!(world.interface.sounds.len(), objects.len());
    }

    /// The command answers 0 and pushes nothing (0x0065CFA9): what lay under its arguments is left, played or not.
    #[test]
    fn playsound_0x0065ceb0_pushes_nothing() {
        let (mut world, area, sound) = sound_world();
        for o in [sound, area, crate::scripting::value::OBJECT_INVALID] {
            let mut ops = vec![Op::Const(Value::Int(9))];
            ops.extend(play_on(o, "e"));
            assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)], "{o}");
        }
    }

    /// PLAYSOUNDSET (0x006624C0) with its three arguments: the probability pushed first, then the entry, the object
    /// last (popped first).
    fn sound_set_on(o: u32, entry: i32, probability: f32) -> Vec<Op> {
        vec![
            Op::Const(Value::Float(probability)),
            Op::Const(Value::Int(entry)),
            Op::Const(Value::Object(o)),
            Op::Action {
                command: PLAY_SOUND_SET,
                args: 3,
            },
        ]
    }

    /// A world with one area and a creature in it: the world, the area, the creature.
    fn creature_world() -> (World, u32, u32) {
        let (mut world, area, _) = sound_world();
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        (world, area, creature)
    }

    fn sound_set(creature: u32, entry: i32, probability: f32) -> SoundRequest {
        SoundRequest::SoundSet {
            creature,
            entry,
            probability,
            force: false,
        }
    }

    /// The object is popped first (0x0066251A), the entry second (0x00662549), the probability third (0x00662564):
    /// each lands in its own field, and the cell under the three is left.
    #[test]
    fn playsoundset_0x006624c0_pops_object_then_entry_then_probability() {
        let (mut world, _, c) = creature_world();
        let mut ops = vec![Op::Const(Value::Int(9))];
        ops.extend(sound_set_on(c, 4, 0.25));
        assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)]);
        assert_eq!(world.interface.sounds, [sound_set(c, 4, 0.25)]);
    }

    /// With 2 arguments the float is not popped (`00662552 CMP argc,2 / JLE`) and stays 0.0 (FLDZ at 0x00662501): the
    /// cell under the two is left, not taken as the probability.
    #[test]
    fn playsoundset_0x006624c0_two_arguments_play_with_probability_0() {
        let (mut world, _, c) = creature_world();
        let ops = vec![
            Op::Const(Value::Float(0.75)),
            Op::Const(Value::Int(4)),
            Op::Const(Value::Object(c)),
            Op::Action {
                command: PLAY_SOUND_SET,
                args: 2,
            },
        ];
        assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Float(0.75)]);
        assert_eq!(world.interface.sounds, [sound_set(c, 4, 0.0)]);
    }

    /// A cell of the wrong type at any of the three pops fails the script (-0x27F, 0x00662534) and plays nothing.
    #[test]
    fn playsoundset_0x006624c0_fails_the_script_on_a_wrong_cell() {
        let (mut world, _, c) = creature_world();
        let wrong_object = vec![
            Op::Const(Value::Float(0.5)),
            Op::Const(Value::Int(4)),
            Op::Const(Value::Int(5)),
            Op::Action {
                command: PLAY_SOUND_SET,
                args: 3,
            },
        ];
        let wrong_entry = vec![
            Op::Const(Value::Float(0.5)),
            Op::Const(Value::Float(4.0)),
            Op::Const(Value::Object(c)),
            Op::Action {
                command: PLAY_SOUND_SET,
                args: 3,
            },
        ];
        let wrong_probability = vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(4)),
            Op::Const(Value::Object(c)),
            Op::Action {
                command: PLAY_SOUND_SET,
                args: 3,
            },
        ];
        for ops in [wrong_object, wrong_entry, wrong_probability] {
            assert!(run_script(&mut world, ops).is_err());
        }
        assert!(world.interface.sounds.is_empty());
    }

    /// `GetCreatureById` (0x005D58C0) answers only a creature: any other kind, an unknown or invalid id, an area or the
    /// module requests nothing (`JZ` at 0x00662581), and the script goes on.
    #[test]
    fn playsoundset_0x006624c0_only_a_creature_plays() {
        let (mut world, area, c) = creature_world();
        let module = world.module();
        let mut others = vec![crate::scripting::value::OBJECT_INVALID, c + 1000, area, module];
        for k in [
            ObjectType::Placeable,
            ObjectType::Sound,
            ObjectType::Trigger,
            ObjectType::Waypoint,
        ] {
            others.push(world.add(k, "o", "o", area, Vec3::ZERO));
        }
        let mut ops: Vec<Op> = others.iter().flat_map(|&o| sound_set_on(o, 4, 0.5)).collect();
        ops.push(Op::Const(Value::Int(1)));
        assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(1)]);
        assert!(world.interface.sounds.is_empty());
    }

    /// A creature asks the backend (0x006B5740) once per call with force 0 (`PUSH 0x0` at 0x006625C6) and the
    /// probability as popped, unclamped.
    #[test]
    fn playsoundset_0x006624c0_asks_the_backend_once_per_call_unforced_unclamped() {
        let (mut world, _, c) = creature_world();
        let mut ops = sound_set_on(c, 1, 2.5);
        ops.extend(sound_set_on(c, 1, -1.0));
        ops.extend(sound_set_on(c, 1, 2.5));
        run_script(&mut world, ops).unwrap();
        assert_eq!(
            world.interface.sounds,
            [sound_set(c, 1, 2.5), sound_set(c, 1, -1.0), sound_set(c, 1, 2.5)]
        );
    }

    /// The entry goes on unchecked (0x006625C9): a negative or large one is requested as it is.
    #[test]
    fn playsoundset_0x006624c0_hands_the_entry_on_unchecked() {
        let (mut world, _, c) = creature_world();
        let mut ops = sound_set_on(c, -3, 0.0);
        ops.extend(sound_set_on(c, 1000, 0.0));
        run_script(&mut world, ops).unwrap();
        assert_eq!(world.interface.sounds, [sound_set(c, -3, 0.0), sound_set(c, 1000, 0.0)]);
    }

    /// The command answers 0 and pushes nothing (0x006625E9), whether a line was asked or not.
    #[test]
    fn playsoundset_0x006624c0_pushes_nothing() {
        let (mut world, area, c) = creature_world();
        for o in [c, area, crate::scripting::value::OBJECT_INVALID] {
            let mut ops = vec![Op::Const(Value::Int(9))];
            ops.extend(sound_set_on(o, 4, 0.5));
            assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)], "{o}");
        }
    }

    fn stop_sound_object() -> Op {
        Op::Action {
            command: STOP_SOUND_OBJECT,
            args: 1,
        }
    }

    /// SOUNDOBJECTSTOP (0x0065BD90): a top cell that is not an object fails the pop (0x0065BDA4, -0x27F): the script
    /// fails and nothing is stopped.
    #[test]
    fn soundobjectstop_0x0065bd90_fails_the_script_without_an_object() {
        let (mut world, _, sound) = sound_world();
        world.get_mut(sound).unwrap().set_sound_flags(true, true);
        assert!(run_script(&mut world, vec![Op::Const(Value::Int(5)), stop_sound_object()]).is_err());
        assert!(run_script(&mut world, vec![text("fire"), stop_sound_object()]).is_err());
        assert!(world.interface.sounds.is_empty());
        assert!(world.get(sound).unwrap().sound_playing());
    }

    /// An id with no object (`GetObjectById` null, 0x0065BDBE) stops nothing, and the script goes on.
    #[test]
    fn soundobjectstop_0x0065bd90_no_object_stops_nothing() {
        let (mut world, _, sound) = sound_world();
        let stack = run_script(
            &mut world,
            vec![
                Op::Const(Value::Object(crate::scripting::value::OBJECT_INVALID)),
                stop_sound_object(),
                Op::Const(Value::Object(sound + 1000)),
                stop_sound_object(),
                Op::Const(Value::Int(1)),
            ],
        )
        .unwrap();
        assert_eq!(stack, [Value::Int(1)]);
        assert!(world.interface.sounds.is_empty());
    }

    /// An object that is not a sound object is not stopped: its cast (slot +0x40) answers null (0x0065BDCB).
    #[test]
    fn soundobjectstop_0x0065bd90_other_kinds_stop_nothing() {
        let (mut world, area, _) = sound_world();
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let trigger = world.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        let module = world.module();
        let mut ops = Vec::new();
        for o in [creature, placeable, trigger, area, module] {
            world.get_mut(o).unwrap().state.insert(SOUND_PLAYING, 1);
            ops.push(Op::Const(Value::Object(o)));
            ops.push(stop_sound_object());
        }
        run_script(&mut world, ops).unwrap();
        assert!(world.interface.sounds.is_empty());
        for o in [creature, placeable, trigger, area, module] {
            assert_eq!(world.get(o).unwrap().state.get(SOUND_PLAYING), Some(&1));
        }
    }

    /// A sound object is handed to `ForScript_StopSoundObject` (0x0065BDCF): its playing flag cleared and the host asked
    /// to stop its event, once per call.
    #[test]
    fn soundobjectstop_0x0065bd90_stops_a_sound_object() {
        let (mut world, _, sound) = sound_world();
        world.get_mut(sound).unwrap().set_sound_flags(false, true);
        run_script(
            &mut world,
            vec![
                Op::Const(Value::Object(sound)),
                stop_sound_object(),
                Op::Const(Value::Object(sound)),
                stop_sound_object(),
            ],
        )
        .unwrap();
        assert!(!world.get(sound).unwrap().sound_playing());
        assert_eq!(
            world.interface.sounds,
            [SoundRequest::StopObject(sound), SoundRequest::StopObject(sound)]
        );
    }

    /// The stop leaves Active (+0x4A0) as it was: 0x007C1FF0 writes the playing flag (+0x4A1) alone.
    #[test]
    fn soundobjectstop_0x0065bd90_leaves_active_as_it_was() {
        let (mut world, _, sound) = sound_world();
        world.get_mut(sound).unwrap().set_sound_flags(true, true);
        run_script(&mut world, vec![Op::Const(Value::Object(sound)), stop_sound_object()]).unwrap();
        let x = world.get(sound).unwrap();
        assert!(x.sound_active() && !x.sound_playing());
        let (mut world, _, sound) = sound_world();
        run_script(&mut world, vec![Op::Const(Value::Object(sound)), stop_sound_object()]).unwrap();
        assert!(!world.get(sound).unwrap().state.contains_key(SOUND_ACTIVE));
    }

    /// The command answers 0 and pushes nothing, whether or not something stopped (0x0065BDD4).
    #[test]
    fn soundobjectstop_0x0065bd90_pushes_nothing() {
        let (mut world, area, sound) = sound_world();
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for o in [sound, creature, crate::scripting::value::OBJECT_INVALID] {
            let stack = run_script(
                &mut world,
                vec![
                    Op::Const(Value::Int(9)),
                    Op::Const(Value::Object(o)),
                    stop_sound_object(),
                ],
            )
            .unwrap();
            assert_eq!(stack, [Value::Int(9)], "{o}");
        }
    }

    /// STOPSOUND (0x00651190) pops its one string (0x006511DA) and asks the backend to stop that event (0x00651203).
    #[test]
    fn stopsound_0x00651190_pops_the_event_and_asks_its_stop() {
        let mut world = World::default();
        let stack = run_script(&mut world, vec![text("amb/fire"), stop_sound()]).unwrap();
        assert!(stack.is_empty());
        assert_eq!(
            world.interface.sounds,
            [SoundRequest::Stop {
                event: "amb/fire".into()
            }]
        );
    }

    /// The string goes to the backend as it was popped: not trimmed, not lowered, the empty one too (0x006511FB).
    #[test]
    fn stopsound_0x00651190_hands_the_string_on_as_it_is() {
        let mut world = World::default();
        run_script(
            &mut world,
            vec![text(" AMB/Fire\t"), stop_sound(), text(""), stop_sound()],
        )
        .unwrap();
        assert_eq!(
            world.interface.sounds,
            [
                SoundRequest::Stop {
                    event: " AMB/Fire\t".into()
                },
                SoundRequest::Stop { event: String::new() },
            ]
        );
    }

    /// A top cell that is not a string fails the pop (0x006511E5): nothing is stopped and the script fails (-0x27F).
    #[test]
    fn stopsound_0x00651190_fails_the_script_without_a_string() {
        let mut world = World::default();
        assert!(run_script(&mut world, vec![Op::Const(Value::Int(5)), stop_sound()]).is_err());
        assert!(world.interface.sounds.is_empty());
        let mut world = World::default();
        assert!(run_script(&mut world, vec![Op::Const(Value::Float(1.0)), stop_sound()]).is_err());
        assert!(world.interface.sounds.is_empty());
    }

    /// One stop per call, in the script's order, among its other sound requests (one call at 0x00651203 each).
    #[test]
    fn stopsound_0x00651190_asks_one_stop_per_call_in_order() {
        let mut world = World::default();
        run_script(
            &mut world,
            vec![
                text("a"),
                stop_sound(),
                Op::Const(Value::Int(3)),
                Op::Action {
                    command: SET_MUSIC_INTENSITY,
                    args: 1,
                },
                text("b"),
                stop_sound(),
                text("a"),
                stop_sound(),
            ],
        )
        .unwrap();
        assert_eq!(
            world.interface.sounds,
            [
                SoundRequest::Stop { event: "a".into() },
                SoundRequest::MusicIntensity(3.0),
                SoundRequest::Stop { event: "b".into() },
                SoundRequest::Stop { event: "a".into() },
            ]
        );
    }

    /// The command answers 0 and pushes nothing (0x00651219): what lay under its argument is left as it was.
    #[test]
    fn stopsound_0x00651190_pushes_nothing() {
        let mut world = World::default();
        let stack = run_script(&mut world, vec![Op::Const(Value::Int(9)), text("a"), stop_sound()]).unwrap();
        assert_eq!(stack, [Value::Int(9)]);
    }

    /// A `sound_gui` of the given cells (row ID, column as asked, text), with every ask it got recorded.
    struct Table {
        cells: Vec<(i32, &'static str, &'static str)>,
        asked: RefCell<Vec<(i32, String)>>,
    }

    impl Table {
        fn new(cells: &[(i32, &'static str, &'static str)]) -> Self {
            Table {
                cells: cells.to_vec(),
                asked: RefCell::new(Vec::new()),
            }
        }

        fn play(&self, row: i32, column: &str) -> Option<String> {
            play_gui_sound(row, column, |row, column| {
                self.asked.borrow_mut().push((row, column.to_owned()));
                self.cells
                    .iter()
                    .find(|c| c.0 == row && c.1 == column)
                    .map(|c| c.2.to_owned())
            })
        }

        fn asked(&self) -> Vec<(i32, String)> {
            self.asked.borrow().clone()
        }
    }

    /// 0x00522C6A: a negative row plays nothing, and the table is not asked.
    #[test]
    fn play_gui_sound_0x00522c30_negative_row_plays_nothing() {
        let t = Table::new(&[
            (-1, "click", "gui/neg"),
            (PLAY_GUI_SOUND_FALLBACK_ROW, "click", "gui/zero"),
        ]);
        assert_eq!(t.play(-1, "Click"), None);
        assert_eq!(t.play(i32::MIN, "Click"), None);
        assert!(t.asked().is_empty());
    }

    /// Row 0 and a positive row are looked up by ID; the cell found is the path.
    #[test]
    fn play_gui_sound_0x00522c30_plays_the_cell_of_the_row() {
        let t = Table::new(&[(0, "click", "gui/zero"), (43, "click", "gui/party/select")]);
        assert_eq!(t.play(43, "click").as_deref(), Some("gui/party/select"));
        assert_eq!(t.play(0, "click").as_deref(), Some("gui/zero"));
    }

    /// 0x00522CB9: the column is trimmed of spaces and tabs at its ends only; inner ones stay.
    #[test]
    fn play_gui_sound_0x00522c30_trims_spaces_and_tabs_off_the_column() {
        let t = Table::new(&[(5, "click", "gui/a"), (6, "click two", "gui/b")]);
        assert_eq!(t.play(5, " \tclick\t ").as_deref(), Some("gui/a"));
        assert_eq!(t.play(6, "\tclick two ").as_deref(), Some("gui/b"));
        assert_eq!(t.asked()[0], (5, "click".to_owned()));
        assert_eq!(t.asked()[1], (6, "click two".to_owned()));
        // Other blanks are not in the set: a newline stays, and the cell is not found.
        let t = Table::new(&[(5, "click", "gui/a")]);
        assert_eq!(t.play(5, "click\n"), None);
        assert_eq!(t.asked()[0], (5, "click\n".to_owned()));
    }

    /// 0x00522CCA: the column has its ASCII A to Z lowered before it is hashed, so any case finds the same column.
    #[test]
    fn play_gui_sound_0x00522c30_lowers_the_column() {
        let t = Table::new(&[(5, "click", "gui/a")]);
        assert_eq!(t.play(5, "Click").as_deref(), Some("gui/a"));
        assert_eq!(t.play(5, "CLICK").as_deref(), Some("gui/a"));
        assert_eq!(t.asked(), vec![(5, "click".to_owned()), (5, "click".to_owned())]);
        // Only A to Z: a letter beyond ASCII keeps its case.
        let t = Table::new(&[]);
        t.play(5, "ÉCLICK");
        assert_eq!(t.asked()[0].1, "Éclick");
    }

    /// 0x004C3310: a column of only spaces and tabs, the empty one too, makes the trim's `substr` throw: nothing plays, the
    /// table is not asked.
    #[test]
    fn play_gui_sound_0x00522c30_blank_column_plays_nothing() {
        let t = Table::new(&[(5, "", "gui/a"), (0, "", "gui/zero")]);
        assert_eq!(t.play(5, ""), None);
        assert_eq!(t.play(5, " \t "), None);
        assert!(t.asked().is_empty());
    }

    /// 0x00522D0E to 0x00522D52: an empty cell, or a row or cell the table lacks, asks row 0's same column (trimmed and
    /// lowered as the first ask was).
    #[test]
    fn play_gui_sound_0x00522c30_empty_cell_falls_back_to_row_0() {
        let t = Table::new(&[(5, "click", ""), (PLAY_GUI_SOUND_FALLBACK_ROW, "click", "gui/zero")]);
        assert_eq!(t.play(5, " Click ").as_deref(), Some("gui/zero"));
        assert_eq!(
            t.asked(),
            vec![
                (5, "click".to_owned()),
                (PLAY_GUI_SOUND_FALLBACK_ROW, "click".to_owned())
            ]
        );
        let t = Table::new(&[(PLAY_GUI_SOUND_FALLBACK_ROW, "click", "gui/zero")]);
        assert_eq!(t.play(99, "Click").as_deref(), Some("gui/zero"));
        // Another column of row 0 is not taken.
        let t = Table::new(&[(PLAY_GUI_SOUND_FALLBACK_ROW, "open", "gui/open")]);
        assert_eq!(t.play(99, "Click"), None);
    }

    /// 0x00522D75: where row 0's cell is empty too, nothing plays.
    #[test]
    fn play_gui_sound_0x00522c30_both_empty_plays_nothing() {
        let t = Table::new(&[(5, "click", ""), (PLAY_GUI_SOUND_FALLBACK_ROW, "click", "")]);
        assert_eq!(t.play(5, "Click"), None);
        assert_eq!(t.asked().len(), 2);
        let t = Table::new(&[]);
        assert_eq!(t.play(0, "Click"), None);
    }

    /// 0x00522D13: a non-empty cell at the row is played; row 0 is not asked.
    #[test]
    fn play_gui_sound_0x00522c30_found_cell_does_not_ask_row_0() {
        let t = Table::new(&[
            (5, "click", "gui/a"),
            (PLAY_GUI_SOUND_FALLBACK_ROW, "click", "gui/zero"),
        ]);
        assert_eq!(t.play(5, "Click").as_deref(), Some("gui/a"));
        assert_eq!(t.asked(), vec![(5, "click".to_owned())]);
    }

    /// 0x00522D0E, 0x00522D82: the path is the cell as the table holds it, not trimmed nor lowered; only its length is
    /// tested, so a cell of blanks is a path.
    #[test]
    fn play_gui_sound_0x00522c30_plays_the_cell_as_it_is() {
        let t = Table::new(&[
            (5, "click", " GUI/Click\t"),
            (6, "click", " "),
            (0, "click", "gui/zero"),
        ]);
        assert_eq!(t.play(5, "Click").as_deref(), Some(" GUI/Click\t"));
        assert_eq!(t.play(6, "Click").as_deref(), Some(" "));
    }

    /// `GuiFSCommand::PlayGUISound` (0x0051BB60) hands the column on as it cut it, untrimmed (0x0051BBFC); the trim at
    /// 0x00522CB9 is what takes the spaces a movie's argument leaves around it.
    #[test]
    fn play_gui_sound_0x00522c30_trims_the_column_the_movie_command_cut() {
        let t = Table::new(&[(5, "click", "gui/a")]);
        let (row, column) = gui_fs_command_play_gui_sound("5  Click\t ");
        assert_eq!((row, column), (5, " Click\t "));
        assert_eq!(t.play(row, column).as_deref(), Some("gui/a"));
        assert_eq!(t.asked(), vec![(5, "click".to_owned())]);
    }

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
