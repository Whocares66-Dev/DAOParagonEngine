//! The sound script commands' handlers (PlaySound, StopSound, the sound objects, the music's intensity and volume state, PlaySoundSet), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::gui::sound::SoundRequest;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::world::objects::trigger::TriggerClass;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    /// PlaySound (`ScriptCommand::PLAYSOUND` 0x0065CEB0): the object and the event's path popped; the event played once
    /// at the position (+0x120) of the object `GetObjectById` finds (`SoundManager::PlayOneShot`): nothing for no
    /// object, an area, the module or the party, or an empty name. What the audio does is the host's
    /// (`Interface::sounds`), asked for here as the exe's handler calls the sound manager: at once, in the call.
    pub(crate) fn play_sound(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let event = m.pop_string()?.to_string();
        let at = self
            .game
            .world
            .get(o)
            .filter(|x| !matches!(x.kind, ObjectType::Area | ObjectType::Module | ObjectType::Party))
            .map(|x| (x.area, x.position));
        if let Some((area, position)) = at
            && !event.is_empty()
        {
            self.game
                .world
                .interface
                .sounds
                .push(SoundRequest::Play { event, area, position });
        }
        Ok(())
    }

    /// StopSound (`ScriptCommand::STOPSOUND` 0x00651190): the path popped, every playing instance of it stopped
    /// (`SoundManager::StopByPath`).
    pub(crate) fn stop_sound(&mut self, m: &mut Machine) -> Result<(), String> {
        let event = m.pop_string()?.to_string();
        self.game.world.interface.sounds.push(SoundRequest::Stop { event });
        Ok(())
    }

    /// PlaySoundObject (`ScriptCommand::SOUNDOBJECTPLAY` 0x0065BD40): the object popped; a sound object (the cast
    /// slot 0x40) is played (`CCSoundObject::Play`, ForScript_PlaySoundObject 0x007C20F0, which acts on the object's
    /// event instance only where it has one, the host's): its playing flag set, its Active left as it is (so not
    /// saved as on).
    pub(crate) fn play_sound_object(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        if let Some(sound) = self.game.world.get_mut(o).and_then(|x| x.sound.as_mut()) {
            sound.playing = true;
            self.game.world.interface.sounds.push(SoundRequest::StartObject(o));
        }
        Ok(())
    }

    /// StopSoundObject (`ScriptCommand::SOUNDOBJECTSTOP` 0x0065BD90): the object popped; a sound object is stopped
    /// (`CCSoundObject::Stop`, ForScript_StopSoundObject 0x007C1FF0): its playing flag cleared, its Active left as it
    /// is (an Active sound stopped this way the sound object's tick may start again: the host's).
    pub(crate) fn stop_sound_object(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        if let Some(sound) = self.game.world.get_mut(o).and_then(|x| x.sound.as_mut()) {
            sound.playing = false;
            self.game.world.interface.sounds.push(SoundRequest::StopObject(o));
        }
        Ok(())
    }

    /// SetMusicIntensity (`ScriptCommand::MUSIC_SETINTENSITY` 0x0065D070): the int popped and handed, as a float, to
    /// the music controller where the sound manager has one (`MusicController::SetIntensity`).
    pub(crate) fn set_music_intensity(&mut self, m: &mut Machine) -> Result<(), String> {
        let intensity = m.pop_int()?;
        self.game
            .world
            .interface
            .sounds
            .push(SoundRequest::MusicIntensity(intensity as f32));
        Ok(())
    }

    /// ActivateSoundByTag (`ScriptCommand::ACTIVATE_SOUND_BY_TAG` 0x0065D0C0 over `CCArea::ActivateSoundByTag`
    /// 0x0067C230 and `SetActive` 0x007C2190): the tag and the int popped; each sound object of the tag in the
    /// controlled creature's area (the area's own list, whose objects its load makes: `world::area::add_sound`) given
    /// Active, any non-zero as 1, and played or stopped where that changes it; the same value again restarts nothing.
    /// Sound objects of other areas are not touched. The playing flag goes with Active here because the audio host makes
    /// an object's event with the object; in the exe `Play` (0x007C20F0) and `Stop` (0x007C1FF0) change the flag only
    /// where the object has an event instance (`audio::sound_object::SoundObjectState::set_active`), so an object whose
    /// event could not be made keeps its flag, which the host's hand-back gives this object at its next tick.
    pub(crate) fn activate_sound_by_tag(&mut self, m: &mut Machine) -> Result<(), String> {
        let tag = m.pop_string()?;
        let active = m.pop_int()? != 0;
        for id in self.in_players_area(ObjectType::Sound, &tag) {
            let Some(sound) = self.game.world.get_mut(id).and_then(|x| x.sound.as_mut()) else {
                continue;
            };
            if sound.active == active {
                continue;
            }
            *sound = crate::world::objects::sound::Sound {
                active,
                playing: active,
            };
            self.game
                .world
                .interface
                .sounds
                .push(SoundRequest::ActivateObject { object: id, active });
        }
        Ok(())
    }

    /// SetMusicVolumeStateByTag (`ScriptCommand::SET_MUSIC_VOLUME_STATE_BY_TAG` 0x0065D1B0): the tag and the int popped;
    /// each music-volume trigger (`CCTriggerAudioMusicVolume`) of the tag in the controlled creature's area given the
    /// state, unchecked, as its `SetEnterState` (0x00799350) stores it; a trigger of another class is passed over.
    pub(crate) fn set_music_volume_state_by_tag(&mut self, m: &mut Machine) -> Result<(), String> {
        let tag = m.pop_string()?;
        let state = m.pop_int()?;
        for id in self.in_players_area(ObjectType::Trigger, &tag) {
            let Some(TriggerClass::MusicVolume(music)) = self
                .game
                .world
                .get_mut(id)
                .and_then(|x| x.trigger.as_mut())
                .map(|t| &mut t.class)
            else {
                continue;
            };
            music.enter_state = state;
            self.game
                .world
                .interface
                .sounds
                .push(SoundRequest::MusicVolumeState { trigger: id, state });
        }
        Ok(())
    }

    /// PlaySoundSet (`ScriptCommand::PLAYSOUNDSET` 0x006624C0): the object and the entry popped, and the probability
    /// for more than 2 arguments alone, else it stays 0.0, the tables' probability (`00662557 CMP dword ptr
    /// [ESP+0x4C],0x2 / JLE`); on a creature (`GetCreatureById`) `CCCreature::PlaySoundSet(entry, probability, 0)`.
    /// Whether a GUI stage's creature speaks it instead is the host's.
    pub(crate) fn play_sound_set(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let o = m.pop_object()?;
        let entry = m.pop_int()?;
        let probability = if args > 2 { m.pop_float()? } else { 0.0 };
        if self.game.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
            self.game.world.interface.sounds.push(SoundRequest::SoundSet {
                creature: o,
                entry,
                probability,
                force: false,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::gui::sound::{SoundRequest, gui_fs_command_play_sound};
    use crate::math::Vec3;
    use crate::scripting::commands::gui::sound_tests_support::tests::{
        creature_world, run_script, sound_set, stop_sound, text,
    };
    use crate::scripting::commands::names::{
        ACTIVATE_SOUND_BY_TAG, PLAY_SOUND_SET, SET_MUSIC_INTENSITY, SET_MUSIC_VOLUME_STATE_BY_TAG,
    };
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::objects::trigger::{MusicVolume, Trigger, TriggerClass};
    use crate::world::state::object::ObjectType;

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
        world.put_in_area(hero, area);
        world.party_state.selection.put(&[hero]);
        (world, area)
    }

    /// A sound object of `tag` in `area` with its Active and playing flags.
    fn sound_in(world: &mut World, area: u32, tag: &str, active: bool) -> u32 {
        let o = world.add(ObjectType::Sound, tag, tag, area, Vec3::ZERO);
        *world.get_mut(o).unwrap().sound.as_mut().unwrap() = crate::world::objects::sound::Sound {
            active,
            playing: active,
        };
        o
    }

    /// A sound object's flags, (Active, playing).
    fn flags(world: &World, o: u32) -> (bool, bool) {
        let s = world.get(o).unwrap().sound.as_ref().expect("a sound object");
        (s.active, s.playing)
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
        world.party_state.selection.put(&[]);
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
            others.push(world.add(k, "fire", "fire", area, Vec3::ZERO));
        }
        run_script(&mut world, activate(0, "fire")).unwrap();
        assert!(world.interface.sounds.is_empty());
        for o in others {
            assert!(world.get(o).unwrap().sound.is_none(), "{o}: no sound object's flags");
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
        world.get_mut(fire).unwrap().sound.as_mut().unwrap().playing = false;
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
        assert_eq!(flags(&world, bare), (true, false), "the flags it was made with");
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

    /// A music-volume trigger of `tag` in `area` (the class the area's load makes it), its enter state `state`.
    fn music_trigger(world: &mut World, area: u32, tag: &str, state: i32) -> u32 {
        let o = world.add(ObjectType::Trigger, tag, tag, area, Vec3::ZERO);
        let mut trigger = Trigger::made(crate::world::area::MUSIC_REGION);
        trigger.class = TriggerClass::MusicVolume(MusicVolume { enter_state: state });
        world.get_mut(o).unwrap().trigger = Some(trigger);
        o
    }

    /// A music-volume trigger's enter state; none for an object of any other class.
    fn enter_state(world: &World, o: u32) -> Option<i32> {
        match world.get(o).unwrap().trigger.as_ref().map(|t| &t.class) {
            Some(TriggerClass::MusicVolume(music)) => Some(music.enter_state),
            _ => None,
        }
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
        world.party_state.selection.put(&[]);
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
}
