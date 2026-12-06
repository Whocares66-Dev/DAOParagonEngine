//! Sound and music: the sounds the scripts ask the host for, kept on their objects, and the music's volume.

use crate::math::Vec3;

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

/// The character a movie's `PlayGUISound` and `StopGUISound` argument is cut at (`PUSH 0x20` at 0x0051BBA0 and
/// 0x0051BC90, `std::wstring::find` from 0).
const GUI_SOUND_SEPARATOR: char = '\u{20}';

/// The cut both `GuiFSCommand` sound commands make of their "<row of sound_gui> <column>" argument, not trimmed: at its
/// first space; the row is the text before it as `ForScript_StringToInt` reads it (`wcstol` base 0, 0x004C0950: leading
/// blanks skipped, the base from the prefix, the rest ignored, 0 for no digits), and the column the text after it
/// (`substr(pos + 1)`). With no space the find answers npos: the row is read from the whole argument, and npos + 1
/// wraps to 0, so the column is the whole argument too.
fn split_row_and_column(args: &str) -> (i32, &str) {
    match args.split_once(GUI_SOUND_SEPARATOR) {
        Some((row, column)) => (crate::scripting::strings::wcstol(row), column),
        None => (crate::scripting::strings::wcstol(args), args),
    }
}

/// `GuiFSCommand::PlayGUISound` 0x0051BB60, a movie's "<row of sound_gui> <column>": the row and the column it hands
/// `GUI::GUIManager::PlayGUISound` (0x00522C30), which is always called. The cut is at the first space (0x0051BBAE) and
/// the column is `substr(pos + 1)` (0x0051BBE5); see [`split_row_and_column`].
pub fn gui_fs_command_play_gui_sound(args: &str) -> (i32, &str) {
    split_row_and_column(args)
}

/// The row of `sound_gui` `GUIManager::PlayGUISound` (0x00522C30) asks for where the row it was given has no sound in
/// the column (`PUSH 0x0` at 0x00522D4E).
const PLAY_GUI_SOUND_FALLBACK_ROW: i32 = 0;

/// `GUI::GUIManager::PlayGUISound` (0x00522C30): the FMOD event path an interface sound of `sound_gui` (table 0x98,
/// `GdaStore::FindTable` at 0x00522C8D) plays, by its row's ID and a column; none where nothing plays. A negative row
/// plays nothing (`JL` at 0x00522C6A). The column is trimmed of spaces and tabs at both ends (`ECString::Trim`
/// 0x004C3310 with 0x00ADEE0C, at 0x00522CB9), its A to Z lowered (`String::ToLowerAscii` 0x004C3970) and hashed
/// (0x004C1150) into the column the table's string getter (its slot +0x20, `CALL EDX` at 0x00522CF0) is asked for; a
/// column of only spaces and tabs, the empty one among them, makes the trim's `substr` throw: nothing plays. Where the
/// cell is empty (its length 0, `CMP` at 0x00522D0E: the getter leaves the empty string for a row or cell the table
/// lacks) the same column of [`PLAY_GUI_SOUND_FALLBACK_ROW`] is asked for (0x00522D15 to 0x00522D52), and nothing plays
/// where that is empty too (0x00522D70). The text found is the path as the table holds it, not trimmed, which the
/// backend's `ForScript_PlaySound` (0x005BC7F0, on `SoundManager::Get` 0x005B9020's manager at 0x00522D89) plays with
/// no position and no settings (2-D). `cell`: the table's text at a row ID and a lowered column, none where it has no
/// such row or cell.
///
/// Left: the table store's global and its +4 (0x00C1D090, tested at 0x00522C70 to 0x00522C82) and `FindTable` finding
/// `sound_gui` are the install's, which always has it. The SEH frame, the security cookie and the strings' constructor
/// and destructors (0x004C0D90, 0x004C0DB0) are the compiler's.
pub fn play_gui_sound(row: i32, column: &str, cell: impl Fn(i32, &str) -> Option<String>) -> Option<String> {
    if row < 0 {
        return None;
    }
    let column = crate::trim(column, &crate::SPACE_AND_TAB)?.to_ascii_lowercase();
    let found = |row: i32| cell(row, &column).filter(|path| !path.is_empty());
    found(row).or_else(|| found(PLAY_GUI_SOUND_FALLBACK_ROW))
}

/// `GuiFSCommand::StopGUISound` 0x0051BC50, a movie's "<row of sound_gui> <column>": the row and the column it hands
/// `GUI::GUIManager::StopGUISound` (0x00522DC0, called at 0x0051BCEC whatever the argument), read as `PlayGUISound`'s
/// are: the cut at the first space (0x0051BC9E), the column `substr(pos + 1)` (0x0051BCD5); see
/// [`split_row_and_column`].
pub fn gui_fs_command_stop_gui_sound(args: &str) -> (i32, &str) {
    split_row_and_column(args)
}

/// `GuiFSCommand::PlaySound` 0x0051D300, a movie's "<event path>": the event `GUI::GUIManager::PlaySound` (0x00522BF0)
/// plays, as the backend's `ForScript_PlaySound` (0x005BC7F0) is called with it, no position and no settings (2-D). The
/// whole argument is the path, not trimmed and not cut (0x0051D32E to 0x0051D36E); an empty one plays nothing, the
/// backend returning before it makes an instance (0x005BC819). None is that nothing.
pub fn gui_fs_command_play_sound(args: &str) -> Option<&str> {
    (!args.is_empty()).then_some(args)
}

impl crate::world::World {
    /// The flags of the sound object `id` of `area`, while it is one: an area's own sound list's objects are the area's
    /// (`CCArea::ReadSoundList` 0x0067DA40, `world::area::add_sound`), and a world made again by a load holds other
    /// objects under the ids, which are left alone.
    pub fn sound_object_mut(&mut self, id: u32, area: u32) -> Option<&mut crate::world::objects::sound::Sound> {
        if self.place(id)?.area != area {
            return None;
        }
        self.sound_mut(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::tests::{action, int, run, s};
    use crate::scripting::commands::gui::sound_tests_support::tests::{
        creature_world, run_script, sound_set, sound_world, stop_sound, text,
    };
    use crate::scripting::commands::names::PLAY_SOUND;
    use crate::scripting::commands::names::PLAY_SOUND_OBJECT;
    use crate::scripting::commands::names::PLAY_SOUND_SET;
    use crate::scripting::commands::names::SET_MUSIC_INTENSITY;
    use crate::scripting::commands::names::STOP_SOUND_OBJECT;
    use crate::scripting::commands::names::{
        ACTIVATE_SOUND_BY_TAG, SET_MUSIC_VOLUME_STATE_BY_TAG, SET_SOUND_SET, STOP_SOUND,
    };
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::objects::trigger::{Trigger, TriggerClass};
    use crate::world::state::object::ObjectType;
    use std::cell::RefCell;

    /// A sound object's flags, (Active, playing).
    fn flags(world: &crate::world::World, o: u32) -> (bool, bool) {
        let s = world.sound(o).expect("a sound object");
        (s.active, s.playing)
    }

    /// A sound object's flags set as a script or a load leaves them.
    fn set_flags(world: &mut crate::world::World, o: u32, active: bool, playing: bool) {
        let sound = world.sound_mut(o).expect("a sound object");
        (sound.active, sound.playing) = (active, playing);
    }

    fn play_sound_object() -> Op {
        Op::Action {
            command: PLAY_SOUND_OBJECT,
            args: 1,
        }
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

    /// A sound object is handed to `ForScript_PlaySoundObject` (0x0065BD7F): the host is asked to start it, once per
    /// call.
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
            world.told::<SoundRequest>(),
            [SoundRequest::StartObject(sound), SoundRequest::StartObject(sound)]
        );
    }

    fn set_music_intensity() -> Op {
        Op::Action {
            command: SET_MUSIC_INTENSITY,
            args: 1,
        }
    }

    /// MUSIC_SETINTENSITY (0x0065D070): a top cell that is not an int fails the pop (0x0065D082, -0x27F): the script
    /// fails and the music is not asked anything.
    #[test]
    fn music_setintensity_0x0065d070_fails_the_script_without_an_int() {
        let mut world = World::default();
        assert!(run_script(&mut world, vec![text("3"), set_music_intensity()]).is_err());
        assert!(run_script(&mut world, vec![Op::Const(Value::Float(3.0)), set_music_intensity()]).is_err());
        assert!(run_script(&mut world, vec![Op::Const(Value::Object(1)), set_music_intensity()]).is_err());
        assert!(world.told::<SoundRequest>().is_empty());
    }

    /// The int becomes the state as a float (`FILD` at 0x0065D0A5, stored at +0x8C by 0x005B6CD0) as it is: no clamp, 0
    /// and negatives kept.
    #[test]
    fn music_setintensity_0x0065d070_hands_the_int_on_as_a_float_unclamped() {
        for n in [3, 0, -2, 100] {
            let mut world = World::default();
            run_script(&mut world, vec![Op::Const(Value::Int(n)), set_music_intensity()]).unwrap();
            assert_eq!(
                world.told::<SoundRequest>(),
                [SoundRequest::MusicIntensity(n as f32)],
                "{n}"
            );
        }
    }

    /// The state goes with a transition of 0 (`FLDZ` at 0x0065D09C into +0x88): the request is the state alone, and
    /// only the state; no other music request (a region's state, with its delay) is made.
    #[test]
    fn music_setintensity_0x0065d070_asks_the_state_with_no_delay() {
        let mut world = World::default();
        run_script(&mut world, vec![Op::Const(Value::Int(2)), set_music_intensity()]).unwrap();
        assert!(matches!(world.told::<SoundRequest>().as_slice(), [SoundRequest::MusicIntensity(s)] if *s == 2.0));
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
            world.told::<SoundRequest>(),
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
        assert!(world.told::<SoundRequest>().is_empty());
    }

    /// The string is popped second: a cell under the object that is not a string fails the script (0x0065CF32, -0x27F).
    #[test]
    fn playsound_0x0065ceb0_fails_the_script_without_a_string() {
        let (mut world, _, sound) = sound_world();
        let ops = vec![Op::Const(Value::Int(5)), Op::Const(Value::Object(sound)), play_sound()];
        assert!(run_script(&mut world, ops).is_err());
        assert!(world.told::<SoundRequest>().is_empty());
    }

    /// An id `GetObjectById` (0x005D5BE0) answers null for plays nothing (0x0065CF5E), and the script goes on: an
    /// invalid or unknown id, an area, the module, the party (none of them a CCObject).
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
        assert!(world.told::<SoundRequest>().is_empty());
    }

    /// The event plays at the object's position as it is at the call (+0x120..+0x128, 0x0065CF60), in its area: moving
    /// the object after does not move the request.
    #[test]
    fn playsound_0x0065ceb0_plays_at_the_objects_place_at_the_call() {
        let (mut world, area, _) = sound_world();
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 2.0, 3.0));
        run_script(&mut world, play_on(c, "amb/fire")).unwrap();
        world.place_mut(c).unwrap().position = Vec3::new(7.0, 8.0, 9.0);
        assert_eq!(
            world.told::<SoundRequest>(),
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
            world.told::<SoundRequest>(),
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
        assert!(world.told::<SoundRequest>().is_empty());
        run_script(&mut world, play_on(sound, " ")).unwrap();
        assert_eq!(
            world.told::<SoundRequest>(),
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
        assert_eq!(world.told::<SoundRequest>().len(), objects.len());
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

    /// The object is popped first (0x0066251A), the entry second (0x00662549), the probability third (0x00662564):
    /// each lands in its own field, and the cell under the three is left.
    #[test]
    fn playsoundset_0x006624c0_pops_object_then_entry_then_probability() {
        let (mut world, _, c) = creature_world();
        let mut ops = vec![Op::Const(Value::Int(9))];
        ops.extend(sound_set_on(c, 4, 0.25));
        assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)]);
        assert_eq!(world.told::<SoundRequest>(), [sound_set(c, 4, 0.25)]);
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
        assert!(world.told::<SoundRequest>().is_empty());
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
            world.told::<SoundRequest>(),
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
        assert_eq!(
            world.told::<SoundRequest>(),
            [sound_set(c, -3, 0.0), sound_set(c, 1000, 0.0)]
        );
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

    /// The two commands on one sound object each, as (name, op).
    const OBJECT_COMMANDS: [(&str, fn() -> Op); 2] = [
        ("SOUNDOBJECTPLAY 0x0065BD40", play_sound_object),
        ("SOUNDOBJECTSTOP 0x0065BD90", stop_sound_object),
    ];

    /// SOUNDOBJECTPLAY (0x0065BD52) and SOUNDOBJECTSTOP (0x0065BDA4): a top cell that is not an object fails the pop
    /// (-0x27F): the script fails, nothing plays or stops, and the object's flags are left.
    #[test]
    fn soundobject_commands_fail_the_script_without_an_object() {
        for (name, op) in OBJECT_COMMANDS {
            let (mut world, _, sound) = sound_world();
            set_flags(&mut world, sound, true, true);
            assert!(
                run_script(&mut world, vec![Op::Const(Value::Int(5)), op()]).is_err(),
                "{name}"
            );
            assert!(run_script(&mut world, vec![text("fire"), op()]).is_err(), "{name}");
            assert!(world.told::<SoundRequest>().is_empty(), "{name}");
            assert_eq!(flags(&world, sound), (true, true), "{name}");
        }
    }

    /// An id with no object (`GetObjectById` null, 0x0065BD6E and 0x0065BDBE) plays or stops nothing, and the script
    /// goes on.
    #[test]
    fn soundobject_commands_with_no_object_do_nothing() {
        for (name, op) in OBJECT_COMMANDS {
            let (mut world, _, sound) = sound_world();
            let stack = run_script(
                &mut world,
                vec![
                    Op::Const(Value::Object(crate::scripting::value::OBJECT_INVALID)),
                    op(),
                    Op::Const(Value::Object(sound + 1000)),
                    op(),
                    Op::Const(Value::Int(1)),
                ],
            )
            .unwrap();
            assert_eq!(stack, [Value::Int(1)], "{name}");
            assert!(world.told::<SoundRequest>().is_empty(), "{name}");
        }
    }

    /// An object that is not a sound object plays or stops nothing: its cast (slot +0x40) answers null (0x0065BD7B,
    /// 0x0065BDCB).
    #[test]
    fn soundobject_commands_on_other_kinds_do_nothing() {
        for (name, op) in OBJECT_COMMANDS {
            let (mut world, area, _) = sound_world();
            let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            let trigger = world.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
            let module = world.module();
            let mut ops = Vec::new();
            for o in [creature, placeable, trigger, area, module] {
                ops.push(Op::Const(Value::Object(o)));
                ops.push(op());
            }
            run_script(&mut world, ops).unwrap();
            assert!(world.told::<SoundRequest>().is_empty(), "{name}");
            for o in [creature, placeable, trigger, area, module] {
                assert!(world.sound(o).is_none(), "{name}: {o}: no sound object's flags");
            }
        }
    }

    /// Both commands answer 0 and push nothing, whether or not something played or stopped (0x0065BD84, 0x0065BDD4):
    /// what lay under the argument is left.
    #[test]
    fn soundobject_commands_push_nothing() {
        for (name, op) in OBJECT_COMMANDS {
            let (mut world, area, sound) = sound_world();
            let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            for o in [sound, creature, crate::scripting::value::OBJECT_INVALID] {
                let ops = vec![Op::Const(Value::Int(9)), Op::Const(Value::Object(o)), op()];
                assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)], "{name}: {o}");
            }
        }
    }

    /// The play and the stop leave Active (+0x4A0) as it was: `ForScript_PlaySoundObject` (0x007C20F0) and 0x007C1FF0
    /// write the playing flag (+0x4A1) alone.
    #[test]
    fn soundobject_commands_leave_active_as_it_was() {
        // (name, op, flags before, flags after, flags after on a fresh object, as made).
        let rows: [(&str, fn() -> Op, (bool, bool), (bool, bool), (bool, bool)); 2] = [
            ("play", play_sound_object, (false, false), (false, true), (true, true)),
            ("stop", stop_sound_object, (true, true), (true, false), (true, false)),
        ];
        for (name, op, before, after, after_fresh) in rows {
            let (mut world, _, sound) = sound_world();
            set_flags(&mut world, sound, before.0, before.1);
            run_script(&mut world, vec![Op::Const(Value::Object(sound)), op()]).unwrap();
            assert_eq!(flags(&world, sound), after, "{name}");
            let (mut world, _, sound) = sound_world();
            run_script(&mut world, vec![Op::Const(Value::Object(sound)), op()]).unwrap();
            assert_eq!(flags(&world, sound), after_fresh, "{name}: the Active it was made with");
        }
    }

    /// A sound object is handed to `ForScript_StopSoundObject` (0x0065BDCF): its playing flag cleared and the host
    /// asked to stop its event, once per call.
    #[test]
    fn soundobjectstop_0x0065bd90_stops_a_sound_object() {
        let (mut world, _, sound) = sound_world();
        set_flags(&mut world, sound, false, true);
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
        assert_eq!(flags(&world, sound), (false, false));
        assert_eq!(
            world.told::<SoundRequest>(),
            [SoundRequest::StopObject(sound), SoundRequest::StopObject(sound)]
        );
    }

    /// STOPSOUND (0x00651190) pops its one string (0x006511DA) and asks the backend to stop that event (0x00651203).
    #[test]
    fn stopsound_0x00651190_pops_the_event_and_asks_its_stop() {
        let mut world = World::default();
        let stack = run_script(&mut world, vec![text("amb/fire"), stop_sound()]).unwrap();
        assert!(stack.is_empty());
        assert_eq!(
            world.told::<SoundRequest>(),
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
            world.told::<SoundRequest>(),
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
        assert!(world.told::<SoundRequest>().is_empty());
        let mut world = World::default();
        assert!(run_script(&mut world, vec![Op::Const(Value::Float(1.0)), stop_sound()]).is_err());
        assert!(world.told::<SoundRequest>().is_empty());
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
            Self {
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

    /// 0x004C3310: a column of only spaces and tabs, the empty one too, makes the trim's `substr` throw: nothing plays,
    /// the table is not asked.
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

    /// The two movie commands as (name, function): `GuiFSCommand::PlayGUISound` 0x0051BB60 and `StopGUISound`
    /// 0x0051BC50.
    const GUI_FS_COMMANDS: [(&str, fn(&str) -> (i32, &str)); 2] = [
        ("PlayGUISound", gui_fs_command_play_gui_sound),
        ("StopGUISound", gui_fs_command_stop_gui_sound),
    ];

    /// Both commands cut at the first space (0x0051BBAE, 0x0051BC9E): the row before it, the column all of what follows
    /// (`substr(pos + 1)`, 0x0051BBE5, 0x0051BCD5), later spaces and all. Only the space (0x20) cuts: a tab does not,
    /// so with no space the column is the whole argument.
    #[test]
    fn gui_fs_commands_cut_at_the_first_space() {
        for (name, command) in GUI_FS_COMMANDS {
            assert_eq!(command("43 Click"), (43, "Click"), "{name}");
            assert_eq!(command("7 Click Two "), (7, "Click Two "), "{name}");
            assert_eq!(command("7  Click"), (7, " Click"), "{name}");
            let cut = format!("5{GUI_SOUND_SEPARATOR}Open");
            assert_eq!(command(&cut), (5, "Open"), "{name}");
            assert_eq!(command("5\tOpen"), (5, "5\tOpen"), "{name}: a tab is not the cut");
        }
    }

    /// The row is `ForScript_StringToInt`'s (0x004C0950, `wcstol` base 0): leading blanks skipped, the base from the
    /// prefix, a sign, the rest ignored, 0 for no digits; the command is handed on all the same.
    #[test]
    fn gui_fs_commands_read_the_row_as_wcstol_base_0() {
        for (name, command) in GUI_FS_COMMANDS {
            assert_eq!(command("0x10 Click"), (16, "Click"), "{name}");
            assert_eq!(command("010 Click"), (8, "Click"), "{name}");
            assert_eq!(command("-3 Click"), (-3, "Click"), "{name}");
            assert_eq!(command("12z Click"), (12, "Click"), "{name}");
            assert_eq!(command("abc Click"), (0, "Click"), "{name}");
            assert_eq!(command("\t9 Click"), (9, "Click"), "{name}");
        }
    }

    /// The argument is not trimmed first: a leading space is the first space (position 0), so the row is read from the
    /// empty text (0) and the column is the rest.
    #[test]
    fn gui_fs_commands_do_not_trim_the_argument() {
        for (name, command) in GUI_FS_COMMANDS {
            assert_eq!(command(" 43 Click"), (0, "43 Click"), "{name}");
            assert_eq!(command("43 "), (43, ""), "{name}");
        }
    }

    /// No space: `find` answers npos, the row is read from the whole argument and npos + 1 wraps to 0 (0x0051BBD6,
    /// 0x0051BCC6), so the column is the whole argument too.
    #[test]
    fn gui_fs_commands_without_a_space_use_the_whole_argument_for_both() {
        for (name, command) in GUI_FS_COMMANDS {
            assert_eq!(command("43"), (43, "43"), "{name}");
            assert_eq!(command("Click"), (0, "Click"), "{name}");
            assert_eq!(command(""), (0, ""), "{name}");
        }
    }

    /// `GUIManager::PlayGUISound` (0x00522C30) and `StopGUISound` (0x00522DC0) are called on every path (0x0051BBFC,
    /// 0x0051BCEC): every argument gives a row and a column, a negative row and an empty column included (the callee is
    /// what drops a negative row).
    #[test]
    fn gui_fs_commands_always_hand_a_row_and_column_on() {
        for (name, command) in GUI_FS_COMMANDS {
            assert_eq!(command("-1 Click"), (-1, "Click"), "{name}");
            assert_eq!(command("0 "), (0, ""), "{name}");
            assert_eq!(command(" "), (0, ""), "{name}");
            assert_eq!(command("  "), (0, " "), "{name}");
        }
    }

    #[test]
    fn set_sound_set_gives_a_creature_its_set_and_default_and_a_save_only_its_set() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        // The template load: both (0x006C06F0).
        crate::world::creature::set_sound_set::load_sound_set(&mut world, hero, "ss_pc_default");
        assert_eq!(
            crate::world::creature::set_sound_set::sound_set(&world, hero),
            "ss_pc_default"
        );
        // SetSoundSet(oCreature, sSoundSet): the object popped first, the name as given, set and default.
        let set = |o: u32, name: &str| vec![s(name), Op::Const(Value::Object(o)), action(SET_SOUND_SET, 2), Op::Retn];
        let (log, stack) = run(&mut world, set(hero, "ss_pc_mHuman_wise"));
        assert!(log.is_empty() && stack.is_empty(), "{log:?} {stack:?}");
        let voice = &world.creature_data(hero).voice;
        assert_eq!(voice.sound_set, "ss_pc_mHuman_wise");
        assert_eq!(voice.default_sound_set, "ss_pc_mHuman_wise");
        // Not a creature: nothing.
        run(&mut world, set(chest, "ss_x"));
        assert!(world.creature(chest).is_none_or(|c| c.voice.sound_set.is_empty()));
        // The save load's 16951 (and the GUI's message): the set alone, the default kept.
        crate::world::creature::set_sound_set::set_sound_set(&mut world, hero, "ss_pc_mhuman_cocky", false);
        let voice = &world.creature_data(hero).voice;
        assert_eq!(voice.sound_set, "ss_pc_mhuman_cocky");
        assert_eq!(voice.default_sound_set, "ss_pc_mHuman_wise");
        // The template's name cut at its first '.' (0x006C0972).
        crate::world::creature::set_sound_set::load_sound_set(&mut world, hero, "ss_pc_mhuman_cocky.fev");
        assert_eq!(
            crate::world::creature::set_sound_set::sound_set(&world, hero),
            "ss_pc_mhuman_cocky"
        );
        // The template load stores its default even when the set is the same name (+0x988 before the call).
        crate::world::creature::set_sound_set::set_sound_set(&mut world, hero, "ss_pc_default", false);
        crate::world::creature::set_sound_set::load_sound_set(&mut world, hero, "ss_pc_default");
        assert_eq!(world.creature_data(hero).voice.default_sound_set, "ss_pc_default");
    }

    #[test]
    fn sounds_kept_on_their_objects_and_queued_for_the_host() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
        world.put_in_area(hero, area);
        let other = world.add(ObjectType::Area, "other", "other", world.module(), Vec3::ZERO);
        let fire = world.add(ObjectType::Sound, "fire", "fire", area, Vec3::new(1.0, 2.0, 3.0));
        let far = world.add(ObjectType::Sound, "fire", "fire", other, Vec3::ZERO);
        let music = world.add(ObjectType::Trigger, "mus", "mus", area, Vec3::ZERO);
        let plain = world.add(ObjectType::Trigger, "mus", "mus", area, Vec3::ZERO);
        world.insert_part(music, Trigger::made(crate::world::area::MUSIC_REGION));
        run(
            &mut world,
            vec![
                // PlaySound(fire, "amb/fire"); PlaySound(fire, ""); StopSound("amb/fire").
                s("amb/fire"),
                Op::Const(Value::Object(fire)),
                action(PLAY_SOUND, 2),
                s(""),
                Op::Const(Value::Object(fire)),
                action(PLAY_SOUND, 2),
                s("amb/fire"),
                action(STOP_SOUND, 1),
                // ActivateSoundByTag("fire", FALSE) twice: the player's area alone, once.
                int(0),
                s("fire"),
                action(ACTIVATE_SOUND_BY_TAG, 2),
                int(0),
                s("fire"),
                action(ACTIVATE_SOUND_BY_TAG, 2),
                // PlaySoundObject(fire): playing, Active left off.
                Op::Const(Value::Object(fire)),
                action(PLAY_SOUND_OBJECT, 1),
                // SetMusicIntensity(3); SetMusicVolumeStateByTag("mus", 2).
                int(3),
                action(SET_MUSIC_INTENSITY, 1),
                int(2),
                s("mus"),
                action(SET_MUSIC_VOLUME_STATE_BY_TAG, 2),
                // PlaySoundSet(hero, 18, 0.0); on a sound object, nothing.
                Op::Const(Value::Float(0.0)),
                int(18),
                Op::Const(Value::Object(hero)),
                action(PLAY_SOUND_SET, 3),
                Op::Const(Value::Float(0.0)),
                int(18),
                Op::Const(Value::Object(fire)),
                action(PLAY_SOUND_SET, 3),
                Op::Retn,
            ],
        );
        assert_eq!(
            world.told::<crate::gui::sound::SoundRequest>(),
            [
                SoundRequest::Play {
                    event: "amb/fire".into(),
                    area,
                    position: Vec3::new(1.0, 2.0, 3.0)
                },
                SoundRequest::Stop {
                    event: "amb/fire".into()
                },
                SoundRequest::ActivateObject {
                    object: fire,
                    active: false
                },
                SoundRequest::StartObject(fire),
                SoundRequest::MusicIntensity(3.0),
                SoundRequest::MusicVolumeState {
                    trigger: music,
                    state: 2
                },
                SoundRequest::SoundSet {
                    creature: hero,
                    entry: 18,
                    probability: 0.0,
                    force: false
                },
            ]
        );
        let flags = |id: u32| world.sound(id).cloned().map(|s| (s.active, s.playing));
        assert_eq!(flags(fire), Some((false, true)));
        assert_eq!(flags(far), Some((true, false)), "another area's, as it was made");
        let enter_state = |id: u32| match world.trigger(id).map(|t| &t.class) {
            Some(TriggerClass::MusicVolume(music)) => Some(music.enter_state),
            _ => None,
        };
        assert_eq!((enter_state(music), enter_state(plain)), (Some(2), None));
    }

    /// The area's load makes each sound object of its own list an object of the area (`CCArea::ReadSoundList`
    /// 0x0067DA40, each added by `CCSoundObject::AddToArea` 0x007C3110), so `ActivateSoundByTag` (0x0065D0C0 over
    /// `CCArea::ActivateSoundByTag` 0x0067C230, which walks the area's list) finds it under the id it was read with:
    /// the `.are`'s ObjectId or a save's. Read Active, a script's FALSE switches it off once and queues the host's
    /// stop. Read inactive, the same FALSE is no change (`SetActive` 0x007C2190) and nothing is queued.
    #[test]
    fn an_areas_sound_objects_are_the_ones_activate_sound_by_tag_reaches() {
        const FILE_ID: u32 = 0x7F00_0010;
        const SAVED_OFF_ID: u32 = 0x7F00_0011;
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
        world.put_in_area(hero, area);
        let sound = |id, active| crate::world::area::SoundObject {
            id: Some(id),
            tag: "amb_fire",
            at: Vec3::new(4.0, 5.0, 0.5),
            turn: crate::math::Quat::IDENTITY,
            active,
        };
        let lit = crate::world::area::add_sound(&mut world, area, sound(FILE_ID, true));
        let off = crate::world::area::add_sound(&mut world, area, sound(SAVED_OFF_ID, false));
        assert_eq!((lit, off), (FILE_ID, SAVED_OFF_ID), "the ids they were read with");
        let flags = |w: &World, id: u32| w.sound(id).cloned().map(|s| (s.active, s.playing));
        assert_eq!(
            flags(&world, lit),
            Some((true, false)),
            "Active as read, the playing flag clear (0x007C1F10)"
        );
        assert_eq!(world.place(lit).unwrap().area, area);
        run(
            &mut world,
            vec![int(0), s("amb_fire"), action(ACTIVATE_SOUND_BY_TAG, 2), Op::Retn],
        );
        assert_eq!(
            world.told::<crate::gui::sound::SoundRequest>(),
            [SoundRequest::ActivateObject {
                object: lit,
                active: false
            }]
        );
        assert_eq!(
            (flags(&world, lit), flags(&world, off)),
            (Some((false, false)), Some((false, false)))
        );
    }

    /// A sound object's flags as the audio host and a save read them: Active 1 and playing clear where none is given,
    /// as the constructor (0x007C1F10) leaves them; the host reaches a sound object of the area it follows only, not an
    /// object of another area or kind under the id.
    #[test]
    fn a_sound_objects_flags_and_its_object_of_the_area() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
        let other_area = world.add(ObjectType::Area, "there", "there", world.module(), Vec3::ZERO);
        let bare = world.add(ObjectType::Sound, "amb", "", area, Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let flags = |w: &World| w.sound(bare).cloned().map(|s| (s.active, s.playing));
        assert_eq!(flags(&world), Some((true, false)), "none given: Active, not playing");
        let sound = world.sound_mut(bare).unwrap();
        (sound.active, sound.playing) = (false, true);
        assert_eq!(flags(&world), Some((false, true)));
        assert!(world.sound(creature).is_none(), "another class has no sound flags");
        assert!(world.sound_object_mut(bare, area).is_some());
        assert!(world.sound_object_mut(bare, other_area).is_none(), "another area's");
        assert!(world.sound_object_mut(creature, area).is_none(), "no sound object");
    }
}
