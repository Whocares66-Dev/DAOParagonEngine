//! The sound script commands' handlers (PlaySound, StopSound, the sound objects, the music's intensity and volume
//! state, PlaySoundSet), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::audio::sound_object::ActiveOrder;
use crate::gui::script_commands::in_players_area;
use crate::gui::sound::SoundRequest;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_float;
use crate::scripting::machine::Machine;
use crate::world::objects::trigger::TriggerClass;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    /// PlaySound (`ScriptCommand::PLAYSOUND` 0x0065CEB0): the object and the event's path popped; the event played once
    /// at the position (+0x120) of the object `GetObjectById` finds (`SoundManager::PlayOneShot`): nothing for no
    /// object, an area, the module or the party, or an empty name. What the audio does is the host's
    /// (a [`SoundRequest`] told), asked for here as the exe's handler calls the sound manager: at once, in the call.
    pub(crate) fn play_sound(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let event = m.pop_string()?;
        let at = self.placed_object(o).map(|x| (x.area, x.position));
        if let Some((area, position)) = at
            && !event.is_empty()
        {
            self.game.world.tell(SoundRequest::Play {
                event: event.to_string(),
                area,
                position,
            });
        }
        Ok(())
    }

    /// StopSound (`ScriptCommand::STOPSOUND` 0x00651190): the path popped, every playing instance of it stopped
    /// (`SoundManager::StopByPath`).
    pub(crate) fn stop_sound(&mut self, m: &mut Machine) -> Result<(), String> {
        let event = m.pop_string()?.to_string();
        self.game.world.tell(SoundRequest::Stop { event });
        Ok(())
    }

    /// PlaySoundObject (`ScriptCommand::SOUNDOBJECTPLAY` 0x0065BD40): the object popped; a sound object (the cast
    /// slot 0x40) is played (`CCSoundObject::Play`, ForScript_PlaySoundObject 0x007C20F0, which acts on the object's
    /// event instance only where it has one, the host's): its playing flag set, its Active left as it is (so not
    /// saved as on).
    pub(crate) fn play_sound_object(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        if self.game.world.sound_mut(o).is_some_and(|s| s.play_sound_object()) {
            self.game.world.tell(SoundRequest::StartObject(o));
        }
        Ok(())
    }

    /// StopSoundObject (`ScriptCommand::SOUNDOBJECTSTOP` 0x0065BD90): the object popped; a sound object is stopped
    /// (`CCSoundObject::Stop`, ForScript_StopSoundObject 0x007C1FF0): its playing flag cleared, its Active left as it
    /// is (an Active sound stopped this way the sound object's tick may start again: the host's).
    pub(crate) fn stop_sound_object(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        if self.game.world.sound_mut(o).is_some_and(|s| s.stop_sound_object()) {
            self.game.world.tell(SoundRequest::StopObject(o));
        }
        Ok(())
    }

    /// SetMusicIntensity (`ScriptCommand::MUSIC_SETINTENSITY` 0x0065D070): the int popped and handed, as a float, to
    /// the music controller where the sound manager has one (`MusicController::SetIntensity`).
    pub(crate) fn set_music_intensity(&mut self, m: &mut Machine) -> Result<(), String> {
        let intensity = m.pop_int()?;
        let order = crate::audio::music_volume_trigger::MusicStateOrder {
            state: intensity,
            delay_s: 0.0,
        };
        self.game.world.tell(SoundRequest::MusicIntensity(order));
        Ok(())
    }

    /// ActivateSoundByTag (`ScriptCommand::ACTIVATE_SOUND_BY_TAG` 0x0065D0C0 over `CCArea::ActivateSoundByTag`
    /// 0x0067C230 and `SetActive` 0x007C2190): the tag and the int popped; each sound object of the tag in the
    /// controlled creature's area (the area's own list, whose objects its load makes: `world::area::add_sound`) given
    /// Active, any non-zero as 1, and played or stopped where that changes it; the same value again restarts nothing.
    pub(crate) fn activate_sound_by_tag(&mut self, m: &mut Machine) -> Result<(), String> {
        let tag = m.pop_string()?;
        let active = m.pop_int()? != 0;
        for id in in_players_area(self.game.world, ObjectType::Sound, &tag) {
            if let Some(order) = self.game.world.sound_mut(id).and_then(|sound| sound.set_active(active)) {
                self.game.world.tell(match order {
                    ActiveOrder::Play => SoundRequest::StartObject(id),
                    ActiveOrder::Stop => SoundRequest::StopObject(id),
                });
            }
        }
        Ok(())
    }

    /// SetMusicVolumeStateByTag (`ScriptCommand::SET_MUSIC_VOLUME_STATE_BY_TAG` 0x0065D1B0): the tag and the int
    /// popped; each music-volume trigger (`CCTriggerAudioMusicVolume`) of the tag in the controlled creature's area
    /// given the state, unchecked, as its `SetEnterState` (0x00799350) stores it, which with the controlled creature
    /// inside asks the music for it at once (its `OnEnter`); a trigger of another class is passed over.
    pub(crate) fn set_music_volume_state_by_tag(&mut self, m: &mut Machine) -> Result<(), String> {
        let tag = m.pop_string()?;
        let state = m.pop_int()?;
        for id in in_players_area(self.game.world, ObjectType::Trigger, &tag) {
            let Some(TriggerClass::MusicVolume(music)) = self.game.world.trigger_mut(id).map(|t| &mut t.class) else {
                continue;
            };
            if let Some(order) = music.set_state(state) {
                self.game.world.tell(SoundRequest::MusicIntensity(order));
            }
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
        let probability = opt_float(m, args, 3, 0.0)?;
        if self.is_creature(o) {
            let set = self
                .game
                .world
                .creature(o)
                .map_or_else(String::new, |c| c.voice.sound_set.clone());
            self.game.world.tell(SoundRequest::SoundSet {
                creature: o,
                set,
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
    use crate::scripting::contract_tests::{action, st};
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value::{self, Float as F, Int as I};
    use crate::world::World;
    use crate::world::objects::trigger::{MusicVolume, Trigger, TriggerClass};
    use crate::world::state::object::ObjectType;

    /// `command` with two arguments over `under` pushed first and `top` last (popped first).
    fn by_tag(command: u16, under: Value, top: Value) -> Vec<Op> {
        vec![Op::Const(under), Op::Const(top), action(command, 2)]
    }

    /// ACTIVATE_SOUND_BY_TAG (0x0065D0C0) with `active` and `tag`: the int pushed first, the tag last (popped first).
    fn activate(active: i32, tag: &str) -> Vec<Op> {
        by_tag(ACTIVATE_SOUND_BY_TAG, I(active), st(tag))
    }

    /// SET_MUSIC_VOLUME_STATE_BY_TAG (0x0065D1B0) with `state` and `tag`: the int pushed first, the tag last (popped
    /// first).
    fn volume_state(state: i32, tag: &str) -> Vec<Op> {
        by_tag(SET_MUSIC_VOLUME_STATE_BY_TAG, I(state), st(tag))
    }

    /// A world whose controlled creature (the hero, selected) stands in an area: the world and the area.
    fn controlled_world() -> (World, u32) {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
        world.put_in_area(hero, area);
        world.party_state_mut().selection.put(&[hero]);
        (world, area)
    }

    /// A sound object of `tag` in `area` with its Active and playing flags.
    fn sound_in(world: &mut World, area: u32, tag: &str, active: bool) -> u32 {
        let o = world.add(ObjectType::Sound, tag, tag, area, Vec3::ZERO);
        let sound = world.sound_mut(o).unwrap();
        sound.set_in_world(true);
        sound.has_instance = true;
        (sound.active, sound.playing) = (active, active);
        o
    }

    /// A sound object's flags, (Active, playing).
    fn flags(world: &World, o: u32) -> (bool, bool) {
        let s = world.sound(o).expect("a sound object");
        (s.active, s.playing)
    }

    /// The objects the told requests name, sorted, each request checked by `of`.
    fn asked(world: &World, of: impl Fn(&SoundRequest) -> Option<u32>) -> Vec<u32> {
        let mut asked: Vec<u32> = world
            .told_iter::<SoundRequest>()
            .map(|r| of(r).unwrap_or_else(|| panic!("{r:?}")))
            .collect();
        asked.sort_unstable();
        asked
    }

    /// ActivateSoundByTag's pops fail the script, nothing touched: the tag is popped first, so a top cell that is not a
    /// string fails it (0x0065D111, -0x27F); the int second, so a cell under the tag that is not an int fails it
    /// (0x0065D13D).
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_fails_the_script_without_a_tag_or_an_int() {
        for ops in [
            by_tag(ACTIVATE_SOUND_BY_TAG, st("fire"), I(0)),
            by_tag(ACTIVATE_SOUND_BY_TAG, F(0.0), st("fire")),
        ] {
            let (mut world, area) = controlled_world();
            let fire = sound_in(&mut world, area, "fire", true);
            assert!(run_script(&mut world, ops).is_err());
            assert!(world.told::<SoundRequest>().is_empty());
            assert_eq!(flags(&world, fire), (true, true));
        }
    }

    /// Any non-zero int is active (`SETNZ` at 0x0065D167), 0 inactive.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_any_non_zero_is_active() {
        for n in [1, 2, -1, i32::MIN] {
            let (mut world, area) = controlled_world();
            let fire = sound_in(&mut world, area, "fire", false);
            run_script(&mut world, activate(n, "fire")).unwrap();
            assert_eq!(flags(&world, fire), (true, true), "{n}");
            assert_eq!(world.told::<SoundRequest>(), [SoundRequest::StartObject(fire)]);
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
        world.party_state_mut().selection.put(&[]);
        let mut ops = activate(0, "fire");
        ops.push(Op::Const(I(1)));
        assert_eq!(run_script(&mut world, ops).unwrap(), [I(1)]);
        assert!(world.told::<SoundRequest>().is_empty());
        assert_eq!(flags(&world, fire), (true, true));
    }

    /// Only the controlled creature's area's sound objects (its slot +0xA0's list, +0x694): one of the tag elsewhere
    /// stays.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_reaches_only_the_controlled_creatures_area() {
        let (mut world, area) = controlled_world();
        let there = world.add(ObjectType::Area, "there", "there", world.module(), Vec3::ZERO);
        let here = sound_in(&mut world, area, "fire", true);
        let away = sound_in(&mut world, there, "fire", true);
        run_script(&mut world, activate(0, "fire")).unwrap();
        assert_eq!(flags(&world, here), (false, false));
        assert_eq!(flags(&world, away), (true, true));
        assert_eq!(world.told::<SoundRequest>(), [SoundRequest::StopObject(here)]);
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
        let asked = asked(&world, |r| match r {
            SoundRequest::StopObject(object) => Some(*object),
            _ => None,
        });
        assert_eq!(asked, [a.min(b), a.max(b)]);
    }

    /// The area's list holds sound objects alone (`GetSoundObjectById` 0x005D59B0): other kinds of the tag are not set.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_other_kinds_are_not_touched() {
        let (mut world, area) = controlled_world();
        let others = [ObjectType::Creature, ObjectType::Placeable, ObjectType::Trigger]
            .map(|k| world.add(k, "fire", "fire", area, Vec3::ZERO));
        run_script(&mut world, activate(0, "fire")).unwrap();
        assert!(world.told::<SoundRequest>().is_empty());
        for o in others {
            assert!(world.sound(o).is_none(), "{o}: no sound object's flags");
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
            world.told::<SoundRequest>(),
            [SoundRequest::StartObject(fire), SoundRequest::StopObject(fire)]
        );
    }

    /// SetActive (0x007C2190) stores the change even when Play or Stop finds no instance (0x007C23D0).
    #[test]
    fn activation_without_a_resolved_event_changes_only_active() {
        let (mut world, area) = controlled_world();
        let fire = sound_in(&mut world, area, "fire", false);
        world.sound_mut(fire).unwrap().has_instance = false;
        run_script(&mut world, activate(1, "fire")).unwrap();
        assert_eq!(flags(&world, fire), (true, false));
        world.sound_mut(fire).unwrap().playing = true;
        run_script(&mut world, activate(0, "fire")).unwrap();
        assert_eq!(flags(&world, fire), (false, true));
        assert!(world.told::<SoundRequest>().is_empty());
    }

    /// The same value is nothing (`JZ` 0x007C21B3): no restart, no request, the playing flag as it was. An object given
    /// no Active is active, as the constructor leaves it.
    #[test]
    fn activate_sound_by_tag_0x0065d0c0_the_same_value_does_nothing() {
        let (mut world, area) = controlled_world();
        let fire = sound_in(&mut world, area, "fire", true);
        world.sound_mut(fire).unwrap().playing = false;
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
        assert!(world.told::<SoundRequest>().is_empty());
        assert_eq!(flags(&world, bare), (true, false), "the flags it was made with");
    }

    /// The by-tag commands answer 0 and push nothing, a match or none: ActivateSoundByTag (0x0065D184), whose
    /// `CCArea::ActivateSoundByTag`'s answer is dropped, and SetMusicVolumeStateByTag (0x0065D270).
    #[test]
    fn the_by_tag_commands_push_nothing() {
        let (mut world, area) = controlled_world();
        sound_in(&mut world, area, "fire", true);
        music_trigger(&mut world, area, "mus", 1);
        for mut ops in [
            activate(0, "fire"),
            activate(0, "none"),
            volume_state(2, "mus"),
            volume_state(2, "none"),
        ] {
            ops.insert(0, Op::Const(I(9)));
            assert_eq!(run_script(&mut world, ops).unwrap(), [I(9)]);
        }
    }

    /// A music-volume trigger of `tag` in `area` (the class the area's load makes it), its enter state `state`, the
    /// controlled creature inside it.
    fn music_trigger(world: &mut World, area: u32, tag: &str, state: i32) -> u32 {
        let o = world.add(ObjectType::Trigger, tag, tag, area, Vec3::ZERO);
        let mut trigger = Trigger::made(crate::world::area::MUSIC_REGION);
        trigger.class = TriggerClass::MusicVolume(MusicVolume {
            enter_state: state,
            inside: true,
            ..MusicVolume::default()
        });
        world.insert_part(o, trigger);
        o
    }

    /// The music asked for `state` at once, as a held trigger's enter (no delay here) and SetMusicIntensity ask it.
    fn order(state: i32) -> crate::audio::music_volume_trigger::MusicStateOrder {
        crate::audio::music_volume_trigger::MusicStateOrder { state, delay_s: 0.0 }
    }

    /// A music-volume trigger's enter state; none for an object of any other class.
    fn enter_state(world: &World, o: u32) -> Option<i32> {
        match world.trigger(o).map(|t| &t.class) {
            Some(TriggerClass::MusicVolume(music)) => Some(music.enter_state),
            _ => None,
        }
    }

    /// SetMusicVolumeStateByTag's pops fail the script, nothing touched: the tag is popped first, so a top cell that is
    /// not a string fails it (0x0065D201, -0x27F); the state second, so a cell under the tag that is not an int fails
    /// it (0x0065D22D).
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_fails_the_script_without_a_tag_or_an_int() {
        for ops in [
            by_tag(SET_MUSIC_VOLUME_STATE_BY_TAG, st("mus"), I(4)),
            by_tag(SET_MUSIC_VOLUME_STATE_BY_TAG, F(4.0), st("mus")),
        ] {
            let (mut world, area) = controlled_world();
            let t = music_trigger(&mut world, area, "mus", 1);
            assert!(run_script(&mut world, ops).is_err());
            assert!(world.told::<SoundRequest>().is_empty());
            assert_eq!(enter_state(&world, t), Some(1));
        }
    }

    /// No controlled creature (0x0065D23C): nothing is touched, and the script goes on.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_without_a_controlled_creature_touches_nothing() {
        let (mut world, area) = controlled_world();
        let t = music_trigger(&mut world, area, "mus", 1);
        world.party_state_mut().selection.put(&[]);
        let mut ops = volume_state(4, "mus");
        ops.push(Op::Const(I(1)));
        assert_eq!(run_script(&mut world, ops).unwrap(), [I(1)]);
        assert!(world.told::<SoundRequest>().is_empty());
        assert_eq!(enter_state(&world, t), Some(1));
    }

    /// Only the controlled creature's area's triggers (its slot +0xA0's list, +0x694): one of the tag elsewhere keeps
    /// its state.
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
        assert_eq!(world.told::<SoundRequest>(), [SoundRequest::MusicIntensity(order(4))]);
    }

    /// Music-volume triggers alone (slot +0x1DC's cast, 0x0067C357): a plain trigger and other kinds of the tag stay.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_sets_music_volume_triggers_alone() {
        let (mut world, area) = controlled_world();
        let others = [ObjectType::Trigger, ObjectType::Creature, ObjectType::Sound]
            .map(|k| world.add(k, "mus", "mus", area, Vec3::ZERO));
        run_script(&mut world, volume_state(4, "mus")).unwrap();
        assert!(world.told::<SoundRequest>().is_empty());
        for o in others {
            assert_eq!(enter_state(&world, o), None, "{o}");
        }
    }

    /// The tag is compared exactly (0x004C0DE0 at 0x0067C364): case and the whole string count; every match is set.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_sets_every_exact_tag_match() {
        let (mut world, area) = controlled_world();
        let a = music_trigger(&mut world, area, "mus", 1);
        let b = music_trigger(&mut world, area, "mus", 2);
        let others = ["Mus", "mus2", "mu"].map(|tag| music_trigger(&mut world, area, tag, 1));
        run_script(&mut world, volume_state(4, "mus")).unwrap();
        assert_eq!((enter_state(&world, a), enter_state(&world, b)), (Some(4), Some(4)));
        for o in others {
            assert_eq!(enter_state(&world, o), Some(1), "{o}");
        }
        assert_eq!(
            world.told::<SoundRequest>(),
            [
                SoundRequest::MusicIntensity(order(4)),
                SoundRequest::MusicIntensity(order(4))
            ]
        );
    }

    /// The state is stored as popped, unchecked (0x0079935B): negatives and large values, and the same value again,
    /// each stored and told.
    #[test]
    fn set_music_volume_state_by_tag_0x0065d1b0_stores_the_state_unchecked_every_time() {
        for n in [-3, 0, 1000] {
            let (mut world, area) = controlled_world();
            let t = music_trigger(&mut world, area, "mus", n);
            run_script(&mut world, volume_state(n, "mus")).unwrap();
            assert_eq!(enter_state(&world, t), Some(n));
            assert_eq!(
                world.told::<SoundRequest>(),
                [SoundRequest::MusicIntensity(order(n))],
                "{n}"
            );
        }
    }

    /// `SetEnterState` (0x00799350) on the trigger the request names: the enter state stored always; with the creature
    /// inside (+0x520), the enter slot (0x00799380) at once with the new state and the enter delay; outside, nothing
    /// more.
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

    /// PLAY_SOUND_SET with `args` arguments over the probability, the entry and the object (popped first).
    fn play_sound_set(probability: Value, entry: Value, object: Value, args: u8) -> Vec<Op> {
        vec![
            Op::Const(probability),
            Op::Const(entry),
            Op::Const(object),
            action(PLAY_SOUND_SET, args),
        ]
    }

    /// With 2 arguments the float is not popped (`00662552 CMP argc,2 / JLE`) and stays 0.0 (FLDZ at 0x00662501): the
    /// cell under the two is left, not taken as the probability.
    #[test]
    fn playsoundset_0x006624c0_two_arguments_play_with_probability_0() {
        let (mut world, _, c) = creature_world();
        let ops = play_sound_set(F(0.75), I(4), Value::Object(c), 2);
        assert_eq!(run_script(&mut world, ops).unwrap(), [F(0.75)]);
        assert_eq!(world.told::<SoundRequest>(), [sound_set(c, 4, 0.0)]);
    }

    /// A cell of the wrong type at any of the three pops fails the script (-0x27F, 0x00662534) and plays nothing.
    #[test]
    fn playsoundset_0x006624c0_fails_the_script_on_a_wrong_cell() {
        let (mut world, _, c) = creature_world();
        for ops in [
            play_sound_set(F(0.5), I(4), I(5), 3),
            play_sound_set(F(0.5), F(4.0), Value::Object(c), 3),
            play_sound_set(I(1), I(4), Value::Object(c), 3),
        ] {
            assert!(run_script(&mut world, ops).is_err());
        }
        assert!(world.told::<SoundRequest>().is_empty());
    }

    /// One stop per call, in the script's order, among its other sound requests (one call at 0x00651203 each).
    #[test]
    fn stopsound_0x00651190_asks_one_stop_per_call_in_order() {
        let mut world = World::default();
        let ops = vec![
            text("a"),
            stop_sound(),
            Op::Const(I(3)),
            action(SET_MUSIC_INTENSITY, 1),
            text("b"),
            stop_sound(),
            text("a"),
            stop_sound(),
        ];
        run_script(&mut world, ops).unwrap();
        assert_eq!(
            world.told::<SoundRequest>(),
            [
                SoundRequest::Stop { event: "a".into() },
                SoundRequest::MusicIntensity(order(3)),
                SoundRequest::Stop { event: "b".into() },
                SoundRequest::Stop { event: "a".into() },
            ]
        );
    }

    /// `GuiFSCommand::PlaySound` 0x0051D300 hands the whole argument on as the event's path, exactly as sent: not
    /// trimmed, not cut at a space (0x0051D32E to 0x0051D36E). The event plays in 2-D, with no settings:
    /// `GUIManager::PlaySound` passes 0 for the position, the flag and the settings (0x00522BF4 to 0x00522BFA), so the
    /// path is all that is handed on (no row or column read from it). An empty argument plays nothing: the backend
    /// returns before it makes an instance (0x005BC819); a blank one is not empty and is handed on.
    #[test]
    fn play_sound_0x0051d300_plays_the_whole_argument_untrimmed() {
        for argument in [
            "gui/click",
            " gui/click ",
            "gui/a b",
            "\tgui/click\n",
            "43 Click",
            "0",
            " ",
        ] {
            assert_eq!(gui_fs_command_play_sound(argument), Some(argument));
        }
        assert_eq!(gui_fs_command_play_sound(""), None);
    }
}
